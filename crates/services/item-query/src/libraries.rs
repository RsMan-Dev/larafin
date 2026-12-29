//! The libraries as folders: one `CollectionFolder` per library, the merged view of the libraries of a kind, and the library an id names.
use laravel::stream::{StreamExt, TryStreamExt};
use laravel::str::Uuid;

use crate::api_access::library_allowed;
use crate::view::{View, view};
use larafin_db::{Image, Library, Text, User};
use larafin_ids::parse_id;
use larafin_libraries::library_children;

async fn libraries_by_name() -> laravel::Result<Vec<Library>> {
    Library::query().order_by(Library::name).get().await
}

/// One `CollectionFolder` per library, by name.
pub async fn library_views(server_id: &str, user: Option<User>) -> laravel::Result<Vec<View>> {
    let rules = larafin_db::current_sort_rules().await?;
    let (mut libraries, counts) = tokio::try_join!(libraries_by_name(), library_children())?;
    libraries.retain(|l| user.as_ref().is_none_or(|u| library_allowed(u, Some(l.id))));
    // One cover read per library, pipelined together rather than one after another.
    let ids: Vec<Uuid> = libraries.iter().map(|l| l.id).collect();
    let covers = laravel::stream::iter(ids.clone().into_iter().map(larafin_images::cover)).buffered(ids.len().max(1)).try_collect::<Vec<_>>().await?;
    Ok(libraries.iter().zip(covers).map(|(library, cover)| {
        let mut folder = view(library, counts.get(&library.id).copied().unwrap_or(0), server_id, &rules);
        if let Some(cover) = cover {
            folder.base.image_tags = Some([(Text::borrowed("Primary"), Image::cache_tag(&cover))].into_iter().collect());
        }
        folder
    }).collect())
}

/// The user's GroupedFolders by kind (`movies` or `tvshows`): the merged view's id and the libraries, when there are two or more.
pub(crate) async fn grouped(user: User) -> laravel::Result<Vec<(String, Uuid, Vec<Uuid>)>> {
    let ids: Vec<Uuid> = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default().grouped_folders.iter().filter_map(|id| parse_id(id)).collect();
    let mut groups: Vec<(String, Uuid, Vec<Uuid>)> = Vec::new();
    if ids.is_empty() {
        return Ok(groups);
    }
    for library in Library::query().filter(Library::id.is_in(ids)).order_by(Library::name).get().await? {
        if !matches!(library.kind.as_str(), "movies" | "tvshows") {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == library.kind) {
            Some(group) => group.2.push(library.id),
            None => groups.push((library.kind.clone(), grouped_view_id(&user, &library.kind), vec![library.id])),
        }
    }
    groups.retain(|g| g.2.len() > 1);
    Ok(groups)
}

/// The id of a user's merged view of one kind, as Jellyfin's named views: from the user's id and the kind.
fn grouped_view_id(user: &User, kind: &str) -> Uuid {
    larafin_db::name_id::guid(&format!("MediaBrowser.Controller.Entities.UserView38_namedview_{}{kind}", user.id.simple()))
}

pub(crate) fn group_name(kind: &str) -> &'static str {
    if kind == "movies" { "Movies" } else { "TV Shows" }
}

/// The library `id` names, by its own id or by the id of one of its physical folders (then with that path).
pub async fn library_of(id: Uuid) -> laravel::Result<Option<(Library, Option<String>)>> {
    Ok(Library::query().get().await?.into_iter().find_map(|l| {
        let path = l.paths.iter().find(|p| larafin_db::name_id::folder_id(p) == id).cloned();
        (l.id == id || path.is_some()).then_some((l, path))
    }))
}
