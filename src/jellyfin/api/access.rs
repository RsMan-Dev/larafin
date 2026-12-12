//! Which items a user may see: library access, parental ratings, blocked tags, playlist sharing.

use std::collections::HashSet;

use laravel::db::{Condition, col};
use laravel::str::Uuid;

use crate::jellyfin::resources::{self, parse_id};
use crate::models::{Item, Library, PlaylistUser, User, UserItem};

/// Playlists show only to their owner, the users they are shared with, or everyone when open.
pub(crate) async fn visible(user: &User) -> laravel::Result<Condition> {
    scoped(user, false).await
}

/// `visible` as the search engine runs it: its tags are the values of the indexed array, not JSON.
pub(crate) async fn visible_engine(user: &User) -> laravel::Result<Condition> {
    scoped(user, true).await
}

async fn scoped(user: &User, engine: bool) -> laravel::Result<Condition> {
    let own = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).pluck(PlaylistUser::playlist_id).await?;
    let mut cond = Item::kind.ne("Playlist") | Item::open_access.eq(true) | Item::id.is_in(&own);
    if let Some((blocked, mut ids)) = library_rule(user) {
        ids.sort();
        let in_library = || if blocked { Item::library_id.is_null() | Item::library_id.is_not_in(ids.clone()) } else { Item::library_id.is_null() | Item::library_id.is_in(ids.clone()) };
        // Blocked mode lists the libraries left open (a small table, not the items): the complement of the blocked ones.
        // A BoxSet lives in the collections library: as Jellyfin, it shows when empty or when a member's library is open to the user.
        let open = if blocked { Library::query().filter(Library::id.is_not_in(&ids)).pluck(Library::id).await? } else { ids.clone() };
        cond &= (Item::kind.ne("BoxSet") & in_library()) | (Item::kind.eq("BoxSet") & member_libraries(open, engine));
    }
    let Some(policy) = user.policy.as_ref() else { return Ok(cond) };
    // A blocked tag hides the item; NULL inherited tags (none) keep it, so the negation is not lost to NULL.
    let blocked = tagged(&policy.blocked_tags, engine).map(|tags| Item::inherited_tags.is_null() | !tags);
    if let Some(blocked) = blocked {
        cond &= blocked;
    }
    if let Some(allowed) = tagged(&policy.allowed_tags, engine) {
        // shortcut: Jellyfin lets the owner through on playlist-only queries; here the user's playlists always pass.
        cond &= allowed | (Item::kind.eq("Playlist") & Item::id.is_in(&own));
    }
    if let Some(rating) = rating_rule(policy) {
        cond &= rating;
    }
    Ok(cond)
}

/// The BoxSets with no member, or one in one of the `open` libraries; `member_library_ids` is NULL for those with none.
fn member_libraries(open: Vec<Uuid>, engine: bool) -> Condition {
    let keys: Vec<String> = open.iter().map(|id| id.simple().to_string()).collect();
    let listed = if engine {
        (!keys.is_empty()).then(|| col("member_library_ids").is_in(keys))
    } else {
        keys.into_iter().map(|key| Item::member_library_ids.json_contains(key)).reduce(|a, b| a | b)
    };
    match listed {
        Some(listed) => Item::member_library_ids.is_null() | listed,
        None => Item::member_library_ids.is_null(),
    }
}

/// Kinds each `UnratedItem` covers, as Jellyfin's `GetBlockUnratedType`.
const UNRATED_KINDS: [(&str, &[&str]); 5] = [
    ("Movie", &["Movie", "BoxSet"]),
    ("Series", &["Series", "Season", "Episode"]),
    ("Trailer", &["Trailer"]),
    ("Book", &["Book", "AudioBook"]),
    ("Music", &["Audio", "MusicAlbum", "MusicArtist", "MusicVideo"]),
];

/// Hides items rated above the user's maximum, and unrated ones of the blocked kinds, as Jellyfin's `SetUser`.
/// The rating is `inherited_rating_*`, kept by the item's hooks: its own, else its parent's. A BoxSet or playlist also
/// needs one member that passes, as Jellyfin's `IsVisible`: `members_rating_*` holds the least member, NULL when it passes.
fn rating_rule(policy: &crate::models::UserPolicy) -> Option<Condition> {
    let kinds: Vec<String> = UNRATED_KINDS.iter().filter(|(t, _)| policy.block_unrated_items.iter().any(|b| b.eq_ignore_ascii_case(t))).flat_map(|(_, k)| k.iter().map(|k| k.to_string())).collect();
    let mut conds = Vec::new();
    if let Some(max) = policy.max_parental_rating {
        let sub = policy.max_parental_sub_rating.unwrap_or(0);
        conds.push(Item::inherited_rating_value.is_null() | Item::inherited_rating_value.lt(max) | (Item::inherited_rating_value.eq(max) & Item::inherited_rating_sub_value.le(sub)));
        conds.push(Item::members_rating_value.is_null() | Item::members_rating_value.lt(max) | (Item::members_rating_value.eq(max) & Item::members_rating_sub_value.le(sub)));
    }
    if !kinds.is_empty() {
        conds.push(Item::kind.is_not_in(kinds) | Item::inherited_rating_value.is_not_null());
    }
    conds.into_iter().reduce(|a, b| a & b)
}

/// Items with one of `tags` among their inherited tags, matched on the clean form, as Jellyfin's `CleanValue`.
fn tagged(tags: &[String], engine: bool) -> Option<Condition> {
    let keys: Vec<String> = tags.iter().filter(|t| !t.trim().is_empty()).map(|t| Item::search_key(t)).collect();
    if engine {
        return (!keys.is_empty()).then(|| col("inherited_tags").is_in(keys));
    }
    keys.into_iter().map(|key| Item::inherited_tags.json_contains(key)).reduce(|a, b| a | b)
}

/// Whether libraries, tags or ratings hide part of the items from `user`.
pub(crate) fn restricted(user: &User) -> bool {
    library_rule(user).is_some() || user.policy.as_ref().is_some_and(|p| !p.blocked_tags.is_empty() || !p.allowed_tags.is_empty() || p.max_parental_rating.is_some() || !p.block_unrated_items.is_empty())
}

/// The item at `id` when `user` may see it.
pub(crate) async fn find_visible(id: Uuid, user: &User) -> laravel::Result<Option<Item>> {
    let Some(item) = Item::find(id).await? else { return Ok(None) };
    Ok(may_see(user, &item).await?.then_some(item))
}

/// Whether `visible(user)` keeps `item`; without restrictions only a private playlist needs a query.
pub(crate) async fn may_see(user: &User, item: &Item) -> laravel::Result<bool> {
    if restricted(user) {
        return Item::query().filter(Item::id.eq(item.id) & visible(user).await?).exists().await;
    }
    if item.kind != "Playlist" || item.open_access {
        return Ok(true);
    }
    PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(item.id) & PlaylistUser::user_id.eq(user.id)).exists().await
}

/// The libraries `user` may open, as Jellyfin's `IsVisible`: `None` for all, else whether the ids are the blocked ones, and the ids.
pub(crate) fn library_rule(user: &User) -> Option<(bool, Vec<Uuid>)> {
    let policy = user.policy.as_ref()?;
    let ids = |folders: &[String]| folders.iter().filter_map(|f| parse_id(f)).collect::<Vec<Uuid>>();
    if !policy.blocked_media_folders.is_empty() {
        Some((true, ids(&policy.blocked_media_folders)))
    } else if policy.enable_all_folders {
        None
    } else {
        Some((false, ids(&policy.enabled_folders)))
    }
}

/// BoxSets reached without a parent: as Jellyfin's top-parent filter, only those of a library the user may open.
pub(crate) fn listed_boxsets(user: &User) -> Option<Condition> {
    let (blocked, ids) = library_rule(user)?;
    let library = if blocked { Item::library_id.is_null() | Item::library_id.is_not_in(ids) } else { Item::library_id.is_null() | Item::library_id.is_in(ids) };
    Some(Item::kind.ne("BoxSet") | library)
}

/// Whether `user` may open an item of `library`; an item outside any library is open to all.
pub(crate) fn library_allowed(user: &User, library: Option<Uuid>) -> bool {
    match (library_rule(user), library) {
        (Some((blocked, ids)), Some(id)) => ids.contains(&id) != blocked,
        _ => true,
    }
}

/// Items with a track of `kind` (`Audio` or `Subtitle`) in one of the comma-separated languages, as Jellyfin's: exact match, `und` for a track without language.
/// An alternate version counts for its primary item, and a folder for what is under it.
// shortcut: loads each item's media per request, a stream table would answer by index when libraries grow.
pub(crate) async fn with_languages(kind: &str, list: &str) -> laravel::Result<Condition> {
    let wanted = resources::csv(list);
    let mut found: HashSet<Uuid> = HashSet::new();
    for item in Item::query().with(Item::media).filter(Item::media_id.is_not_null()).get().await? {
        let hit = item.media_data().into_iter().flat_map(|m| &m.streams).any(|s| s.kind == kind && wanted.iter().any(|w| same_language(w, s.language.as_deref())));
        if hit {
            found.insert(item.primary_version_id.unwrap_or(item.id));
        }
    }
    let mut frontier: Vec<Uuid> = found.iter().copied().collect();
    while !frontier.is_empty() {
        let items = Item::query().filter(Item::id.is_in(&frontier)).get().await?;
        frontier = items.iter().flat_map(|i| [i.parent_id, i.series_id]).flatten().filter(|id| found.insert(*id)).collect();
    }
    Ok(Item::id.is_in(found.into_iter().collect::<Vec<Uuid>>()))
}

/// A track's language is its code, or `und` when it has none.
pub(crate) fn same_language(wanted: &str, track: Option<&str>) -> bool {
    match track.filter(|t| !t.is_empty()) {
        Some(track) => track == wanted,
        None => wanted == "und",
    }
}

/// Items with a `user_item` row of this user matching `cond`.
pub(crate) fn user_item(user: &User, cond: Condition) -> Condition {
    Item::id.is_in(UserItem::query().filter(UserItem::user_id.eq(user.id) & cond).select_column(UserItem::item_id))
}
