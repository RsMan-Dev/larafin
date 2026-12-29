//! The conditions of a query: the SQL ones, and the ones the search engine runs too, so that it returns only the keys that can pass.
use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::api_access::{user_item, visible, with_languages};
use crate::artists::{artist_names, with_album_artist, with_artist};
use crate::libraries::grouped;
use crate::parent::{Parent, parent_in};
use crate::playlists::{playlists_id, playlists_view_id};
use crate::query::ItemQuery;
use crate::resolution::{resolution, version_of};
use crate::search::{engine_driver, searched};
use larafin_db::{Genre, Item, Person, PlaylistEntry, User, UserItem};
use larafin_ids::csv_ids;

/// The user's filters as conditions on items, one per clause.
pub async fn conditions(user: &User, query: &ItemQuery) -> laravel::Result<Vec<Condition>> {
    conditions_with(user, query, parent_in(query).await?).await
}

/// The conditions the search engine runs for the query's filters without its term, when they cover all of the SQL
/// ones but `visible`, which the engine's callers add for a restricted user; `None` otherwise.
pub async fn engine_conditions(user: &User, query: &ItemQuery) -> laravel::Result<Option<Vec<Condition>>> {
    let query = ItemQuery { search_term: None, ..query.clone() };
    let (_, engine, complete) = split_conditions(user, &query, parent_in(&query).await?).await?;
    Ok(complete.then_some(engine))
}

/// `conditions` with the parent already read by `parent_of`.
async fn conditions_with(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<Vec<Condition>> {
    let mut conds = split_conditions(user, query, parent).await?.0;
    conds.push(visible(user).await?);
    Ok(conds)
}

/// The code of the one letter that a name bound compares as exactly as SQL does: the engine's `initial` is the
/// first character's, and sort names compare by bytes (Postgres's column is "C"); `None` for any other bound.
fn initial_of(bound: &str, rules: &larafin_db::SortRules) -> Option<i64> {
    let sort = rules.filter(bound);
    let mut chars = sort.chars();
    let letter = chars.next().filter(|_| chars.next().is_none() && sort == bound.to_lowercase())?;
    Some(i64::from(u32::from(letter)))
}

/// Whether the `IncludeItemTypes` and `ExcludeItemTypes` of `query` let items of `kind` through.
fn lists_kind(query: &ItemQuery, kind: &str) -> bool {
    let named = |kinds: Option<&str>| kinds.is_some_and(|kinds| larafin_media_source::csv(kinds).iter().any(|k| k == kind));
    (query.include_item_types.is_none() || named(query.include_item_types.as_deref())) && !named(query.exclude_item_types.as_deref())
}

/// The SQL conditions, the ones the search engine runs too, and whether the engine's are all of the SQL ones but `visible`.
pub async fn split_conditions(user: &User, query: &ItemQuery, parent: Option<Parent>) -> laravel::Result<(Vec<Condition>, Vec<Condition>, bool)> {
    let rules = larafin_db::current_sort_rules().await?;
    // `visible` is added by the callers, the engine's ones with their own (a second read of the playlists here).
    let mut conds = vec![Item::primary_version_id.is_null()];
    // The conditions the search engine runs itself, so that it returns only the keys that can pass.
    let mut engine = vec![Item::primary_version_id.is_null()];
    // Dedicated engines only: `database` can't filter on `initial`, nor on the document fields it has no column for.
    let dedicated = !matches!(engine_driver().as_str(), "database" | "discard");
    // As Jellyfin, extras have no top parent so only a query by ids reaches them.
    if query.ids.is_none() {
        both(&mut conds, &mut engine, Item::owner_id.is_null());
        if query.parent_id.is_none() && let Some(boxsets) = crate::api_access::listed_boxsets(user) {
            both(&mut conds, &mut engine, boxsets);
        }
    }
    if let Some(Parent { id, special, library }) = parent {
        let recursive = query.recursive == Some(true);
        let (boxset, playlist) = (special.iter().any(|k| k == "BoxSet"), special.iter().any(|k| k == "Playlist"));
        let library = library.map(|(l, _)| l.id);
        // A merged view of GroupedFolders lists the items of its libraries, as its library alone would.
        if let Some((_, _, members)) = grouped(user.clone()).await?.into_iter().find(|g| g.1 == id) {
            both(&mut conds, &mut engine, Item::library_id.is_in(members));
            if !recursive {
                both(&mut conds, &mut engine, Item::parent_id.is_null());
            }
        } else {
            match (library, recursive) {
                // The playlists folder, also by the user's id it carried before.
                _ if id == playlists_id() || id == user.id || id == playlists_view_id(user) => both(&mut conds, &mut engine, Item::kind.eq("Playlist")),
                _ if boxset => {
                    conds.push(Item::id.is_in(db::table("collection_item").select(["item_id"]).filter(col("collection_id").eq(id))));
                    if dedicated { engine.push(col("collections").eq(id)); }
                }
                _ if playlist => {
                    conds.push(Item::id.is_in(PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(id)).select_column(PlaylistEntry::item_id)));
                    if dedicated { engine.push(col("playlists").is_in(vec![id])); }
                }
                // Jellyfin lists under a library the collections holding one of its items.
                // shortcut: a physical folder of a library with several paths lists the whole library, split by path if one asks.
                // A listing whose types leave the BoxSets out skips that lookup, as the films screen.
                (Some(id), true) if !lists_kind(query, "BoxSet") => both(&mut conds, &mut engine, Item::library_id.eq(id)),
                (Some(id), true) => {
                    let sets = db::table("collection_item").filter(col("item_id").is_in(Item::query().filter(Item::library_id.eq(id)).select_column(Item::id)));
                    if dedicated {
                        // The engine has no join: the sets are read first, so the whole listing can still run in it.
                        let sets: Vec<Uuid> = sets.distinct().pluck("collection_id").await?;
                        both(&mut conds, &mut engine, Item::library_id.eq(id) | Item::id.is_in(sets));
                    } else {
                        conds.push(Item::library_id.eq(id) | Item::id.is_in(sets.select(["collection_id"])));
                    }
                }
                (Some(id), false) => both(&mut conds, &mut engine, Item::library_id.eq(id) & Item::parent_id.is_null()),
                (None, true) => both(&mut conds, &mut engine, Item::parent_id.eq(id) | Item::series_id.eq(id)),
                (None, false) => both(&mut conds, &mut engine, Item::parent_id.eq(id)),
            }
        }
    }
    if let Some(kinds) = query.include_item_types.as_deref() {
        both(&mut conds, &mut engine, Item::kind.is_in(larafin_media_source::csv(kinds)));
    }
    if let Some(kinds) = query.exclude_item_types.as_deref() {
        both(&mut conds, &mut engine, Item::kind.is_not_in(larafin_media_source::csv(kinds)));
    }
    if let Some(types) = query.media_types.as_deref().filter(|t| !t.is_empty()) {
        // Only movies and episodes carry a media type here, and it is Video.
        let video = larafin_media_source::csv(types).iter().any(|t| t.eq_ignore_ascii_case("Video"));
        both(&mut conds, &mut engine, Item::kind.is_in(if video { vec!["Movie", "Episode", "Video", "MusicVideo"] } else { Vec::new() }));
    }
    if let Some(ids) = query.person_ids.as_deref() {
        let ids = csv_ids(ids);
        conds.push(Item::people.exists_where(Person::id.is_in(ids.clone())));
        if dedicated { engine.push(col("people").is_in(ids)); }
    }
    // Artists are named on the tracks and albums; the ids are those of the MusicArtist items.
    if let Some(ids) = query.artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_artist(&names) | with_album_artist(&names));
        if dedicated { engine.push(engine_any("artists", &names) | engine_any("album_artists", &names)); }
    }
    if let Some(ids) = query.contributing_artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_artist(&names));
        engine.push(engine_any("artists", &names));
    }
    if let Some(ids) = query.album_artist_ids.as_deref() {
        let names = artist_names(ids).await?;
        conds.push(with_album_artist(&names));
        if dedicated { engine.push(engine_any("album_artists", &names)); }
    }
    if let Some(names) = query.artists.as_deref() {
        let names = names.split('|').map(String::from).collect::<Vec<_>>();
        conds.push(with_artist(&names));
        engine.push(engine_any("artists", &names));
    }
    if let Some(ids) = query.album_ids.as_deref() {
        both(&mut conds, &mut engine, Item::parent_id.is_in(csv_ids(ids)));
    }
    if let Some(genres) = query.genres.as_deref() {
        let names = genres.split('|').map(String::from).collect::<Vec<_>>();
        conds.push(Item::genres.exists_where(Genre::name.is_in(names.clone())));
        if dedicated { engine.push(engine_any("genres", &names)); }
    }
    // Jellyfin matches the item's own tags by CleanValue, not those it inherits.
    if let Some(tags) = query.tags.as_deref() {
        let keys = tags.split('|').map(Item::search_key).collect::<Vec<_>>();
        conds.push(any_of(keys.iter().map(|t| Item::clean_tags.json_contains(t.as_str()))));
        engine.push(engine_any("clean_tags", &keys));
    }
    let mut studios: Vec<String> = query.studios.as_deref().map(|s| s.split('|').map(String::from).collect()).unwrap_or_default();
    if let Some(ids) = query.studio_ids.as_deref() {
        let wanted = larafin_media_source::csv(ids);
        studios.extend(crate::browse::all_studio_names().await?.into_iter().filter(|n| wanted.contains(&larafin_item_resources::studio_id(n))));
    }
    if query.studios.is_some() || query.studio_ids.is_some() {
        conds.push(any_of(studios.iter().map(|n| Item::studios.json_contains(n.as_str()))));
        engine.push(engine_any("studios", &studios));
    }
    if let Some(ids) = query.ids.as_deref() {
        both(&mut conds, &mut engine, Item::id.is_in(csv_ids(ids)));
    }
    if let Some(ids) = query.exclude_item_ids.as_deref() {
        both(&mut conds, &mut engine, Item::id.is_not_in(csv_ids(ids)));
    }
    // SQL only: the search documents index these numbers as sortable alone, so the engine is left out (`complete` is false).
    if let Some(ids) = query.ancestor_ids.as_deref() {
        let ids = csv_ids(ids);
        conds.push(Item::series_id.is_in(ids.clone()) | Item::parent_id.is_in(ids.clone()) | Item::library_id.is_in(ids));
    }
    if let Some(n) = query.parent_index_number {
        conds.push(Item::parent_index_number.eq(n));
    }
    if let Some(n) = query.index_number {
        conds.push(Item::index_number.eq(n));
    }
    let letter =|bound: &str| initial_of(bound, &rules).filter(|_| dedicated);
    if let Some(prefix) = query.name_starts_with.as_deref() {
        conds.push(Item::sort_name.starts_with(rules.filter(prefix)) | Item::sort_name.starts_with(prefix.to_lowercase()));
        if let Some(code) = letter(prefix) {
            engine.push(col("initial").eq(code));
        }
    }
    // Jellyfin compares these bounds, normalized as its SortName, with that SortName.
    if let Some(bound) = query.name_starts_with_or_greater.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.ge(rules.filter(bound)));
        if let Some(code) = letter(bound) {
            engine.push(col("initial").ge(code));
        }
    }
    if let Some(bound) = query.name_less_than.as_deref().filter(|n| !n.is_empty()) {
        conds.push(Item::sort_name.lt(rules.filter(bound)));
        if let Some(code) = letter(bound) {
            engine.push(col("initial").lt(code));
        }
    }
    if let Some(list) = query.years.as_deref() {
        both(&mut conds, &mut engine, Item::year.is_in(larafin_media_source::csv(list).iter().filter_map(|y| y.parse().ok()).collect::<Vec<i32>>()));
    }
    // As Jellyfin, these flags describe programmes: other items are neither, unless a movie query asks for movies.
    let types = query.include_item_types.as_deref().unwrap_or("");
    let movie_types = larafin_media_source::csv(types).iter().any(|t| t == "Movie" || t == "Trailer");
    if query.is_series == Some(true) || (query.is_movie == Some(true) && !types.is_empty() && !movie_types) {
        both(&mut conds, &mut engine, Item::id.is_in(Vec::<Uuid>::new()));
    }
    if let Some(list) = query.audio_languages.as_deref() {
        conds.push(with_languages("Audio", list, false));
        engine.push(with_languages("Audio", list, true));
    }
    if let Some(list) = query.subtitle_languages.as_deref() {
        conds.push(with_languages("Subtitle", list, false));
        engine.push(with_languages("Subtitle", list, true));
    }
    if let Some(locked) = query.is_locked {
        both(&mut conds, &mut engine, Item::lock_data.eq(locked));
    }
    // Every item is a file on disk, none virtual nor missing. Jellyfin reads one to three location types as
    // `IsVirtualItem = types.Contains(Virtual)`, so a list naming `Virtual` matches none.
    let locations = query.location_types.as_deref().map(larafin_media_source::csv).unwrap_or_default();
    if query.is_missing == Some(true) || ((1..4).contains(&locations.len()) && locations.iter().any(|l| l == "Virtual")) {
        both(&mut conds, &mut engine, Item::id.is_in(Vec::<Uuid>::new()));
    }
    // The frame is a column only SQL reads: the search engine's documents carry none, so these conditions stay out of `engine`.
    match resolution(query.is_hd == Some(false), query.is_hd == Some(true), query.is_4k == Some(true)) {
        Some(bucket) => {
            let passing = || Item::query().filter(bucket.clone());
            // A folder answers on its descendants: its children, the episodes of its series, and the members of its BoxSet.
            let folder = Item::id.is_in(passing().filter(Item::parent_id.is_not_null()).select_column(Item::parent_id))
                | Item::id.is_in(passing().filter(Item::series_id.is_not_null()).select_column(Item::series_id))
                | Item::id.is_in(db::table("collection_item").select(["collection_id"]).filter(col("item_id").is_in(passing().select_column(Item::id))));
            conds.push((Item::kind.is_in(Item::LEAF_KINDS) & bucket.clone()) | (!Item::kind.is_in(Item::LEAF_KINDS) & folder));
        }
        // As Jellyfin, a resolution filter with no bucket asked for (`is4K=false` alone) matches nothing.
        None if query.is_hd.is_some() || query.is_4k.is_some() => conds.push(Item::id.is_in(Vec::<Uuid>::new())),
        None => {}
    }
    if let Some(n) = query.min_width {
        conds.push(Item::width.ge(n) | version_of(Item::width.ge(n)));
    }
    if let Some(n) = query.min_height {
        conds.push(Item::height.ge(n) | version_of(Item::height.ge(n)));
    }
    if let Some(n) = query.max_width {
        conds.push(Item::width.le(n) & !version_of(Item::width.gt(n)));
    }
    if let Some(n) = query.max_height {
        conds.push(Item::height.le(n) & !version_of(Item::height.gt(n)));
    }
    if let Some(term) = searched(query) {
        // shortcut: dedicated engines return at most 1000 keys, raise with .limit() if a term can match more.
        // The database engine's filters would repeat the outer query's and cost SQLite its covering index.
        let filters = if dedicated { engine.as_slice() } else { &[] };
        let mut found = filters.iter().cloned().fold(Item::search(Item::search_key(term)), |search, c| search.filter(c)).keys().await?;
        // As 12.4's provider, the sort name also matches when it holds the term's sort shape ("a martinez" as "martinez");
        // read apart so that an empty match leaves the filtered query nothing to scan.
        let shape = rules.key(term);
        if !shape.is_empty() {
            found.extend(Item::query().filter(Item::sort_name.contains(shape)).pluck(Item::id).await?);
        }
        conds.push(Item::id.is_in(found));
    }
    let mut flags = larafin_media_source::csv(query.filters.as_deref().unwrap_or_default());
    match query.is_favorite {
        Some(true) => flags.push("IsFavorite".to_owned()),
        Some(false) => {
            conds.push(!user_item(user, UserItem::is_favorite.eq(true)));
            if dedicated { engine.push(col("favorite_of").is_not_in(vec![user.id])); }
        }
        None => {}
    }
    if let Some(played) = query.is_played {
        flags.push(if played { "IsPlayed" } else { "IsUnplayed" }.to_owned());
    }
    // As Jellyfin's ApplyFilters, opposite filters together are an ArgumentException: a 400.
    if [("IsFolder", "IsNotFolder"), ("IsPlayed", "IsUnplayed"), ("Likes", "Dislikes")].iter().any(|(a, b)| flags.iter().any(|f| f == a) && flags.iter().any(|f| f == b)) {
        return Err(laravel::abort(400));
    }
    for flag in flags {
        // The likes have no document field the engine reads: they stay in SQL.
        let (sql, document) = match flag.as_str() {
            "IsFolder" => (!Item::kind.is_in(Item::LEAF_KINDS), None),
            "IsNotFolder" => (Item::kind.is_in(Item::LEAF_KINDS), None),
            "Dislikes" => (user_item(user, UserItem::likes.eq(false)), None),
            "IsFavorite" => (user_item(user, UserItem::is_favorite.eq(true)), Some(col("favorite_of").is_in(vec![user.id]))),
            "IsPlayed" => (user_item(user, UserItem::played.eq(true)), Some(col("played_by").is_in(vec![user.id]))),
            "IsUnplayed" => (!user_item(user, UserItem::played.eq(true)), Some(col("played_by").is_not_in(vec![user.id]))),
            "IsResumable" => (user_item(user, UserItem::position_ms.gt(0)), Some(col("resumable_for").is_in(vec![user.id]))),
            "Likes" => (user_item(user, UserItem::likes.eq(true)), None),
            "IsFavoriteOrLikes" => (user_item(user, UserItem::is_favorite.eq(true) | UserItem::likes.eq(true)), None),
            _ => continue,
        };
        conds.push(sql);
        if let Some(document) = document.filter(|_| dedicated) { engine.push(document); }
    }
    let complete = conds.len() == engine.len();
    Ok((conds, engine, complete))
}

/// A condition that both SQL and the search engine run.
fn both(conds: &mut Vec<Condition>, engine: &mut Vec<Condition>, condition: Condition) {
    engine.push(condition.clone());
    conds.push(condition);
}

/// The conditions ORed, or none when there are none: an empty list matches no item.
pub(crate) fn any_of(conditions: impl Iterator<Item = Condition>) -> Condition {
    conditions.reduce(|a, b| a | b).unwrap_or_else(|| Item::id.is_in(Vec::<Uuid>::new()))
}

/// The engine's form of `any_of` over an array field: an element of `field` equals one of `values`.
fn engine_any(field: &str, values: &[String]) -> Condition {
    col(field).is_in(values.to_vec())
}
