//! The tree a device browses: the libraries of the account, in each the shelves Jellyfin gives its kind, then the items.
//! An object's id says all there is to answer: `0`, a library's or an item's id, `{library}:{shelf}`, `{library}:genre:{name}`.

use laravel::db::col;
use laravel::str::Uuid;

use crate::control::Fault;
use larafin_db::{Item, Library, User};
use larafin_ids::parse_id;
use larafin_item_query::ItemQuery;

/// The most given at once: a device asks for the rest.
const PAGE: u64 = 200;

/// The items of a shelf of the latest or the ones begun.
const SHORT: u64 = 50;

/// What a folder holds: folders of the server's own, or the items of a query.
enum Held {
    Folders(Vec<(String, String)>),
    Items(Box<ItemQuery>, u64),
}

/// The shelves of a library of this kind, by the end of their id.
fn shelves(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "movies" => &[("resume", "Continue Watching"), ("latest", "Latest"), ("all", "Movies"), ("favorites", "Favorites"), ("genres", "Genres")],
        "tvshows" => &[("resume", "Continue Watching"), ("latest", "Latest"), ("all", "Series"), ("favorites", "Favorites"), ("genres", "Genres")],
        "music" => &[("latest", "Latest"), ("all", "Albums"), ("artists", "Artists"), ("songs", "Songs"), ("favorites", "Favorites"), ("genres", "Genres")],
        _ => &[],
    }
}

/// The kinds a library's own list holds, and those of what plays in it.
fn kinds(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "movies" => ("Movie", "Movie"),
        "tvshows" => ("Series", "Episode"),
        _ => ("MusicAlbum", "Audio"),
    }
}

/// A number that changes with the library: a device then reads its folders again.
pub(crate) async fn version() -> laravel::Result<u32> {
    let last = Item::query().order_by(Item::created_at.desc()).first().await?;
    Ok(last.map_or(0, |item| item.created_at.as_second() as u32))
}

async fn libraries(user: &User) -> laravel::Result<Vec<Library>> {
    let rule = larafin_item_query::library_rule(user);
    let open = |library: &Library| rule.as_ref().is_none_or(|(blocked, ids)| ids.contains(&library.id) != *blocked);
    Ok(Library::query().order_by(Library::name.asc()).get().await?.into_iter().filter(open).collect())
}

/// Lists `query` as `user` sees it, its films with what they are played by, and how many there are in all.
async fn listed(user: &User, query: &ItemQuery, limit: u64) -> laravel::Result<(Vec<Item>, u64)> {
    let found = larafin_item_query::conditions(user, query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    let total = found.clone().count().await?;
    let found = larafin_item_query::order_by_sort(found, query.sort_by.as_deref(), query.sort_order.as_deref(), user).order_by(col("sort_name").asc()).order_by(Item::id.asc());
    Ok((found.with((Item::media, Item::series)).offset(query.start_index).limit(limit).get().await?, total))
}

/// The library and the end of the id of one of its shelves.
fn shelf(id: &str) -> Option<(Uuid, &str)> {
    let (library, shelf) = id.split_once(':')?;
    Some((parse_id(library)?, shelf))
}

/// What the folder `id` holds; None when there is no such folder.
async fn held(user: &User, id: &str) -> laravel::Result<Option<Held>> {
    let all = u64::MAX;
    if id == "0" {
        return Ok(Some(Held::Folders(libraries(user).await?.into_iter().map(|l| (l.id.simple().to_string(), l.name)).collect())));
    }
    let of = |library: Uuid, kinds: &str| ItemQuery { parent_id: Some(library.simple().to_string()), recursive: Some(true), include_item_types: Some(kinds.to_owned()), sort_by: Some("SortName".to_owned()), ..Default::default() };
    if let Some((library, shelf)) = shelf(id) {
        let Some(library) = libraries(user).await?.into_iter().find(|l| l.id == library) else { return Ok(None) };
        let (list, plays) = kinds(&library.kind);
        let newest = |by: &str| (Some(by.to_owned()), Some("Descending".to_owned()));
        let query = match shelf {
            "all" => of(library.id, list),
            "songs" => of(library.id, "Audio"),
            "artists" => of(library.id, "MusicArtist"),
            "favorites" => ItemQuery { is_favorite: Some(true), ..of(library.id, &format!("{list},{plays}")) },
            "latest" => {
                let (sort_by, sort_order) = newest("DateCreated");
                return Ok(Some(Held::Items(Box::new(ItemQuery { sort_by, sort_order, ..of(library.id, if library.kind == "music" { list } else { plays }) }), SHORT)));
            }
            "resume" => {
                let (sort_by, sort_order) = newest("DatePlayed");
                return Ok(Some(Held::Items(Box::new(ItemQuery { sort_by, sort_order, filters: Some("IsResumable".to_owned()), ..of(library.id, plays) }), SHORT)));
            }
            "genres" => {
                let genres = larafin_item_query::all_genres().await?;
                let ids: Vec<Uuid> = genres.iter().map(|g| g.0).collect();
                let held = larafin_names::genre_counts(user, &of(library.id, list), &ids).await?;
                let mut names: Vec<String> = genres.into_iter().filter(|(id, _)| held.contains_key(&id.simple().to_string())).map(|g| g.1).collect();
                names.sort();
                return Ok(Some(Held::Folders(names.into_iter().map(|name| (format!("{}:genre:{name}", library.id.simple()), name)).collect())));
            }
            _ => match shelf.strip_prefix("genre:") {
                Some(name) => ItemQuery { genres: Some(name.to_owned()), ..of(library.id, list) },
                None => return Ok(None),
            },
        };
        return Ok(Some(Held::Items(Box::new(query), all)));
    }
    let Some(id) = parse_id(id) else { return Ok(None) };
    if let Some(library) = libraries(user).await?.into_iter().find(|l| l.id == id) {
        let shelves = shelves(&library.kind);
        if !shelves.is_empty() {
            return Ok(Some(Held::Folders(shelves.iter().map(|(end, name)| (format!("{}:{end}", id.simple()), (*name).to_owned())).collect())));
        }
        return Ok(Some(Held::Items(Box::new(ItemQuery { parent_id: Some(id.simple().to_string()), sort_by: Some("SortName".to_owned()), ..Default::default() }), all)));
    }
    let Some(item) = larafin_item_query::find_visible(id, user).await? else { return Ok(None) };
    let query = match item.kind.as_str() {
        "MusicArtist" => of(id, "MusicAlbum"),
        // In the order they are told or played, not by name.
        "Season" | "MusicAlbum" => ItemQuery { sort_by: Some("ParentIndexNumber,IndexNumber".to_owned()), ..of(id, "Episode,Audio") },
        "Series" => ItemQuery { sort_by: Some("IndexNumber".to_owned()), ..of(id, "Season") },
        "BoxSet" | "Playlist" => ItemQuery { parent_id: Some(id.simple().to_string()), ..Default::default() },
        "Folder" | "PhotoAlbum" => ItemQuery { parent_id: Some(id.simple().to_string()), sort_by: Some("SortName".to_owned()), ..Default::default() },
        _ => return Ok(None),
    };
    Ok(Some(Held::Items(Box::new(query), all)))
}

/// The folder an object of the server's own is in, and its title.
async fn own(user: &User, id: &str) -> laravel::Result<Option<(String, String)>> {
    if id == "0" {
        let name = laravel::config().section::<larafin_settings::Server>().name.clone();
        return Ok(Some(("-1".to_owned(), name)));
    }
    let libraries = libraries(user).await?;
    if let Some((library, shelf)) = shelf(id) {
        let Some(library) = libraries.into_iter().find(|l| l.id == library) else { return Ok(None) };
        if let Some(genre) = shelf.strip_prefix("genre:") {
            return Ok(Some((format!("{}:genres", library.id.simple()), genre.to_owned())));
        }
        return Ok(shelves(&library.kind).iter().find(|(end, _)| *end == shelf).map(|(_, name)| (library.id.simple().to_string(), (*name).to_owned())));
    }
    Ok(parse_id(id).and_then(|id| libraries.into_iter().find(|l| l.id == id)).map(|l| ("0".to_owned(), l.name)))
}

pub(crate) type Answer = std::result::Result<Vec<(&'static str, String)>, Fault>;

/// `Browse` and `Search`.
pub(crate) async fn answer(user: &User, base: &str, action: &str, argument: &impl Fn(&str) -> String) -> laravel::Result<Answer> {
    let (start, asked) = (argument("StartingIndex").parse::<u64>().unwrap_or(0), argument("RequestedCount").parse::<u64>().unwrap_or(0));
    let page = if asked == 0 { PAGE } else { asked.min(PAGE) };
    let missing = Fault(701, "No such object");
    let (objects, returned, total) = if action == "Search" {
        let id = argument("ContainerID");
        let Some(query) = searched(&id, &argument("SearchCriteria")) else { return Ok(Err(Fault(708, "Unsupported or invalid search criteria"))) };
        let (items, total) = listed(user, &ItemQuery { start_index: start, ..query }, page).await?;
        (items.iter().map(|item| crate::didl::item(item, &id, base, true)).collect::<String>(), items.len() as u64, total)
    } else {
        let id = argument("ObjectID");
        if argument("BrowseFlag") == "BrowseMetadata" {
            let object = match own(user, &id).await? {
                Some((parent, title)) => crate::didl::folder(&id, &parent, &title),
                None => {
                    let Some(mut item) = (match parse_id(&id) { Some(id) => larafin_item_query::find_visible(id, user).await?, None => None }) else { return Ok(Err(missing)) };
                    item.load((Item::media, Item::series)).await?;
                    let parent = item.parent_id.or(item.library_id).map_or_else(|| "0".to_owned(), |id| id.simple().to_string());
                    crate::didl::item(&item, &parent, base, true)
                }
            };
            (object, 1, 1)
        } else {
            match held(user, &id).await? {
                None => return Ok(Err(missing)),
                Some(Held::Folders(folders)) => {
                    let shown = folders.iter().skip(start as usize).take(page as usize);
                    (shown.clone().map(|(child, title)| crate::didl::folder(child, &id, title)).collect(), shown.count() as u64, folders.len() as u64)
                }
                Some(Held::Items(query, most)) => {
                    let (items, total) = listed(user, &ItemQuery { start_index: start, ..*query }, page.min(most.saturating_sub(start))).await?;
                    // In its own season an episode needs no series' name.
                    let apart = id.contains(':');
                    (items.iter().map(|item| crate::didl::item(item, &id, base, apart)).collect(), items.len() as u64, total.min(most))
                }
            }
        }
    };
    Ok(Ok(vec![("Result", crate::didl::document(&objects)), ("NumberReturned", returned.to_string()), ("TotalMatches", total.to_string()), ("UpdateID", version().await?.to_string())]))
}

/// The items below `id` that `criteria` asks: a class of media, and words of a title. None when it asks for none of them.
fn searched(id: &str, criteria: &str) -> Option<ItemQuery> {
    let wants = |class: &str| criteria.contains(class);
    let kinds = if wants("object.container.album") {
        "MusicAlbum"
    } else if wants("object.container.person") {
        "MusicArtist"
    } else if wants("object.container.playlist") {
        "Playlist"
    } else if wants("object.item.audioItem") {
        "Audio"
    } else if wants("object.item.imageItem") {
        "Photo"
    } else if wants("object.item.videoItem") {
        "Movie,Episode,MusicVideo,Video"
    } else if criteria.trim() == "*" || wants("dc:title") {
        "Movie,Episode,MusicVideo,Video,Audio"
    } else {
        return None;
    };
    let words = criteria.split_once("dc:title").and_then(|(_, rest)| rest.split('"').nth(1)).filter(|words| !words.is_empty());
    let parent = id.split(':').next().and_then(parse_id).map(|id| id.simple().to_string());
    Some(ItemQuery { parent_id: parent, recursive: Some(true), include_item_types: Some(kinds.to_owned()), search_term: words.map(str::to_owned), sort_by: Some("SortName".to_owned()), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::searched;

    #[test]
    fn a_search_names_a_class_and_words() {
        let query = searched("0", "upnp:class derivedfrom \"object.item.videoItem\" and dc:title contains \"matrix\"").unwrap();
        assert_eq!((query.include_item_types.as_deref(), query.search_term.as_deref(), query.parent_id), (Some("Movie,Episode,MusicVideo,Video"), Some("matrix"), None));
        assert_eq!(searched("0", "*").unwrap().search_term, None);
        assert!(searched("0", "upnp:genre = \"x\"").is_none());
    }
}
