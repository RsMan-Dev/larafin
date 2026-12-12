//! Which items a user may see: library access, parental ratings, blocked tags, playlist sharing.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::cache;
use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::jellyfin::resources::{self, parse_id};
use crate::models::{Item, PlaylistUser, User, UserItem};

/// Bumped by `forget_hidden`: the keys carry it, so the lists cached before are no longer read.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Forgets the cached access lists, called by every write that changes what the search engine indexes of an item.
pub(crate) fn forget_hidden() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn access_key(parts: &str) -> String {
    format!("access:{}:{parts}", GENERATION.load(Ordering::SeqCst))
}

/// Playlists show only to their owner, the users they are shared with, or everyone when open.
pub(crate) async fn visible(user: &User) -> laravel::Result<Condition> {
    let own = PlaylistUser::query().filter(PlaylistUser::user_id.eq(user.id)).pluck(PlaylistUser::playlist_id).await?;
    let mut cond = Item::kind.ne("Playlist") | Item::open_access.eq(true) | Item::id.is_in(&own);
    if let Some((blocked, mut ids)) = library_rule(user) {
        ids.sort();
        let in_library = || if blocked { Item::library_id.is_null() | Item::library_id.is_not_in(ids.clone()) } else { Item::library_id.is_null() | Item::library_id.is_in(ids.clone()) };
        // A BoxSet lives in the collections library: as Jellyfin, it shows when empty or when a member's library is open to the user.
        let hidden = hidden_sets("collection_item", "collection_id", in_library(), format!("lib:{blocked}:{ids:?}")).await?;
        cond &= (Item::kind.ne("BoxSet") & in_library()) | (Item::kind.eq("BoxSet") & Item::id.is_not_in(hidden));
    }
    let Some(policy) = user.policy.as_ref() else { return Ok(cond) };
    let blocked = inherits_tag(&policy.blocked_tags).await?;
    if let Some(blocked) = blocked.clone() {
        cond &= !blocked;
    }
    if let Some(allowed) = inherits_tag(&policy.allowed_tags).await? {
        // shortcut: Jellyfin lets the owner through on playlist-only queries; here the user's playlists always pass.
        cond &= allowed | (Item::kind.eq("Playlist") & Item::id.is_in(&own));
    }
    if let Some(rating) = rating_rule(policy).await? {
        if policy.max_parental_rating.is_some() {
            let allowed = match blocked {
                Some(blocked) => rating.clone() & !blocked,
                None => rating.clone(),
            };
            let mut unrated = policy.block_unrated_items.clone();
            unrated.sort();
            let mut tags = policy.blocked_tags.clone();
            tags.sort();
            let country = crate::jellyfin::api::localization::rating_country().await?;
            let key = format!("allowed:{:?}:{:?}:{unrated:?}:{tags:?}:{country}", policy.max_parental_rating, policy.max_parental_sub_rating);
            cond &= with_allowed_member(allowed, key).await?;
        }
        cond &= rating;
    }
    Ok(cond)
}

/// The `set` ids of `table` that have members, none of which `open` admits: hidden as Jellyfin's `IsVisible`.
/// `key` names `open` for the cache: two calls with the same key must admit the same items.
async fn hidden_sets(table: &'static str, set: &'static str, open: Condition, key: String) -> laravel::Result<Vec<Uuid>> {
    cache::store("memory")?.remember(&access_key(&format!("hidden:{table}:{set}:{key}")), 10.minutes(), || async move {
        let members = db::table(table).select([set]).distinct();
        let with: Vec<Uuid> = members.pluck(col(set)).await?;
        let shown: Vec<Uuid> = members.filter(col("item_id").is_in(Item::query().filter(open).select_column(Item::id))).pluck(col(set)).await?;
        let shown: HashSet<Uuid> = shown.into_iter().collect();
        Ok(with.into_iter().filter(|id| !shown.contains(id)).collect())
    })
    .await
}

/// BoxSet and Playlist `IsVisible` under a maximum rating: hidden when they have members and none passes `allowed`.
async fn with_allowed_member(allowed: Condition, key: String) -> laravel::Result<Condition> {
    let boxsets = hidden_sets("collection_item", "collection_id", allowed.clone(), key.clone()).await?;
    let playlists = hidden_sets("playlist_entries", "playlist_id", allowed, key).await?;
    Ok((Item::kind.ne("BoxSet") | Item::id.is_not_in(boxsets)) & (Item::kind.ne("Playlist") | Item::id.is_not_in(playlists)))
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
/// An item without rating takes its parent's, up to two levels, as `OfficialRatingForComparison`.
async fn rating_rule(policy: &crate::models::UserPolicy) -> laravel::Result<Option<Condition>> {
    let kinds: Vec<String> = UNRATED_KINDS.iter().filter(|(t, _)| policy.block_unrated_items.iter().any(|b| b.eq_ignore_ascii_case(t))).flat_map(|(_, k)| k.iter().map(|k| k.to_string())).collect();
    if policy.max_parental_rating.is_none() && kinds.is_empty() {
        return Ok(None);
    }
    let country = crate::jellyfin::api::localization::rating_country().await?;
    let scored: Vec<(String, Option<(i32, i32)>)> = cache::store("memory")?.remember(&access_key(&format!("scored:{country}")), 10.minutes(), || async {
        let ratings: Vec<Option<String>> = Item::query().filter(Item::official_rating.is_not_null()).distinct().pluck(Item::official_rating).await?;
        Ok(ratings.into_iter().flatten().map(|r: String| {
            let score = crate::jellyfin::api::localization::rating_score(&r, &country).map(|s| s.parts());
            (r, score)
        }).collect())
    }).await?;
    let mut conds = Vec::new();
    if let Some(max) = policy.max_parental_rating {
        let limit = (max, policy.max_parental_sub_rating.unwrap_or(0));
        let over: Vec<String> = scored.iter().filter(|(_, s)| s.is_some_and(|s| s > limit)).map(|(r, _)| r.clone()).collect();
        conds.push(!rated_as(&over).await?);
    }
    if !kinds.is_empty() {
        let rated: Vec<String> = scored.iter().filter(|(_, s)| s.is_some()).map(|(r, _)| r.clone()).collect();
        conds.push(Item::kind.is_not_in(kinds) | rated_as(&rated).await?);
    }
    Ok(conds.into_iter().reduce(|a, b| a & b))
}

/// Items whose own rating, else their parent's or grandparent's, is one of `ratings`; never NULL, so it negates safely.
async fn rated_as(ratings: &[String]) -> laravel::Result<Condition> {
    let own = || Item::official_rating.is_not_null() & Item::official_rating.ne("") & Item::official_rating.is_in(ratings.to_vec());
    let none = || Item::official_rating.is_null() | Item::official_rating.eq("");
    let mut sorted = ratings.to_vec();
    sorted.sort();
    let parents: Vec<Uuid> = cache::store("memory")?.remember(&access_key(&format!("rated:{sorted:?}")), 10.minutes(), || async {
        let rated: Vec<Uuid> = Item::query().filter(Item::parent_id.is_in(Item::query().filter(own()).select_column(Item::id))).distinct().pluck(Item::parent_id).await?.into_iter().flatten().collect();
        let through_ids = Item::query().filter(none() & Item::parent_id.is_in(&rated)).select_column(Item::id);
        let through: Vec<Uuid> = Item::query().filter(Item::parent_id.is_in(through_ids)).distinct().pluck(Item::parent_id).await?.into_iter().flatten().collect();
        Ok(rated.into_iter().chain(through).collect())
    }).await?;
    Ok(own() | (none() & Item::parent_id.is_not_null() & Item::parent_id.is_in(parents)))
}

/// Items carrying one of `tags`, or under a series or up to two parents that does, as Jellyfin's inherited tags.
/// Matched on `clean_tags`, as Jellyfin's `CleanValue`: case, accents and punctuation do not count.
async fn inherits_tag(tags: &[String]) -> laravel::Result<Option<Condition>> {
    let mut sorted: Vec<&String> = tags.iter().filter(|t| !t.trim().is_empty()).collect();
    if sorted.is_empty() {
        return Ok(None);
    }
    sorted.sort();
    let (ids, parents): (Vec<Uuid>, Vec<Uuid>) = cache::store("memory")?.remember(&access_key(&format!("tags:{sorted:?}")), 10.minutes(), || async {
        let tagged = tags.iter().filter(|t| !t.trim().is_empty()).map(|t| Item::clean_tags.json_contains(Item::search_key(t))).reduce(|a, b| a | b);
        let ids: Vec<Uuid> = match tagged {
            Some(tagged) => Item::query().filter(tagged).pluck(Item::id).await?,
            None => Vec::new(),
        };
        // The tagged items and their children: a parent in this list is a parent or a grandparent carrying the tag.
        let mut parents = ids.clone();
        if !ids.is_empty() {
            parents.extend(Item::query().filter(Item::parent_id.is_in(&ids)).pluck(Item::id).await?);
        }
        Ok((ids, parents))
    }).await?;
    // The null guards keep the negation true for an item without series or parent.
    Ok(Some(Item::id.is_in(&ids) | (Item::series_id.is_not_null() & Item::series_id.is_in(&ids)) | (Item::parent_id.is_not_null() & Item::parent_id.is_in(&parents))))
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
