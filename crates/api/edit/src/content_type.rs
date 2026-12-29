use std::collections::BTreeMap;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use larafin_configuration::NameValuePair;
use larafin_db::{AdminPolicy, Item, User};
use larafin_ids::parse_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContentType {
    content_type: Option<String>,
}

/// The `contenttypes` section: the content type of each containing folder, as Jellyfin's `ContentTypes`.
#[derive(Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub(crate) struct ContentTypes(pub(crate) BTreeMap<String, Option<String>>);

/// Entries keyed by item id (before folders) move to the item's containing folder, unless it has its own.
pub(crate) async fn stored_types() -> laravel::Result<ContentTypes> {
    let mut stored: ContentTypes = serde_json::from_value(laravel::resolve::<larafin_preferences::Preferences>().await?.section("contenttypes").await?)?;
    let by_id: Vec<(String, Uuid)> = stored.0.keys().filter_map(|k| Uuid::parse_str(k).ok().map(|id| (k.clone(), id))).collect();
    for (key, id) in by_id {
        let value = stored.0.remove(&key).flatten();
        if let (Some(item), Some(value)) = (Item::find(id).await?, value)
            && let Some(folder) = containing_folder(&item)
        {
            stored.0.entry(folder).or_insert(Some(value));
        }
    }
    Ok(stored)
}

/// The folders above `folder`, nearest first, as Jellyfin's item parents.
pub(crate) fn ancestors(folder: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(folder.rsplit_once('/').map(|(p, _)| p), |p| p.rsplit_once('/').map(|(q, _)| q))
}

/// Jellyfin's `ContainingFolderPath`: a folder is its own, a file's is its parent.
pub(crate) fn containing_folder(item: &Item) -> Option<String> {
    let path = item.path.as_deref()?.trim_end_matches('/');
    Some(if !item.leaf() { path.to_owned() } else { path.rsplit_once('/').map_or(String::new(), |(dir, _)| dir.to_owned()) })
}

/// `POST /items/{id}/content_type?contentType=`: kept by containing folder, as Jellyfin; an empty type clears it.
pub async fn content_type(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<ContentType>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let Some(folder) = containing_folder(&item) else { return Ok(NoContent) };
    let mut stored = stored_types().await?;
    match q.content_type.filter(|t| !t.trim().is_empty()) {
        Some(content_type) => stored.0.insert(folder, Some(content_type)),
        None => stored.0.remove(&folder),
    };
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("contenttypes", &serde_json::to_value(&stored)?).await?;
    Ok(NoContent)
}

/// As Jellyfin's `GetContentTypeOptions`; a movie or show level (or none inherited) offers only those.
pub(crate) fn content_type_options(inherited: Option<&str>) -> Vec<NameValuePair> {
    const ALL: [(&str, &str); 7] = [("Movies", "movies"), ("Music", "music"), ("Shows", "tvshows"), ("Books", "books"), ("HomeVideos", "homevideos"), ("MusicVideos", "musicvideos"), ("Photos", "photos")];
    let restricted = matches!(inherited, None | Some("movies") | Some("tvshows"));
    std::iter::once(("Inherit", "")).chain(ALL)
        .filter(|(_, value)| !restricted || value.is_empty() || matches!(*value, "movies" | "tvshows"))
        .map(|(name, value)| NameValuePair { name: Some(name.into()), value: Some(value.into()) })
        .collect()
}
