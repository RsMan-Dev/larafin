//! The virtual folders of the dashboard: a library's name, its folders and its options, kept as the client sent them.

use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{db, storage};
use serde::Serialize;

use larafin_configuration::LibraryOptions;
use larafin_db::{AdminPolicy, Library, User};
use larafin_json::Json;
use larafin_libraries::{relative, reported, shown};

/// A library folder as stored; as Jellyfin, a folder that does not exist is refused.
pub(crate) async fn folder(path: &str) -> laravel::Result<String> {
    let path = relative(path)?;
    if !path.is_empty() && !storage::disk("media")?.directory_exists(&path).await? {
        return Err(laravel::abort(400));
    }
    Ok(path)
}

pub(crate) fn paths(library: &Library) -> Vec<String> {
    library.paths.to_vec()
}

pub(crate) async fn by_name(name: &str) -> laravel::Result<Library> {
    Library::first_where(Library::name.eq(name)).await?.or_abort(404)
}

pub(crate) async fn scan(library: &Library, refresh: bool) -> laravel::Result<()> {
    if refresh {
        larafin_jobs::dispatch_once(library.id).await?;
    }
    Ok(())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VirtualFolderQuery {
    name: Option<String>,
    new_name: Option<String>,
    collection_type: Option<String>,
    paths: Option<String>,
    path: Option<String>,
    #[serde(default)]
    refresh_library: bool,
}

/// `GET /Library/VirtualFolders`
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<VirtualFolder>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let libraries = Library::query().order_by(Library::name).get().await?;
    let mut folders = Vec::new();
    for l in &libraries {
        let mut locations: Vec<String> = paths(l).iter().map(|p| shown(p)).collect();
        locations.sort();
        let options = reported(l, &locations)?;
        let collection_type = if l.kind == "mixed" { String::new() } else { l.kind.clone() };
        let primary_image_item_id = larafin_images::cover(l.id).await?.is_some().then(|| l.id.simple().to_string());
        let refresh_status = refresh_status(l).await?;
        folders.push(VirtualFolder { name: l.name.clone(), locations, collection_type, library_options: options, item_id: l.id.simple().to_string(), primary_image_item_id, refresh_status });
    }
    Ok(Json(folders))
}

/// Jellyfin's `RefreshStatus`: `Active` while the library scans, `Queued` while a scan waits, else `Idle`.
// shortcut: no RefreshProgress, the scan does not count its files; clients see Active without a percentage.
pub(crate) async fn refresh_status(library: &Library) -> laravel::Result<&'static str> {
    if larafin_jobs::scanning(library.id).await? {
        return Ok("Active");
    }
    Ok(if larafin_jobs::queued(library.id).await? { "Queued" } else { "Idle" })
}

/// A library as the dashboard lists it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct VirtualFolder {
    name: String,
    locations: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    collection_type: String,
    library_options: LibraryOptions,
    item_id: String,
    primary_image_item_id: Option<String>,
    refresh_status: &'static str,
}

/// `POST /Library/VirtualFolders?name=&collectionType=&paths=`: options may also carry the paths.
pub async fn store(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>, Valid(body): Valid<NewLibrary>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // As Jellyfin's name pattern: no empty name, no leading or trailing space.
    let name = q.name.as_deref().filter(|n| !n.is_empty() && n.trim() == *n).or_abort(400)?;
    // jellyfin-web's "Home videos and photos" library is scanned as photos; no collectionType is mixed content.
    let kind = match q.collection_type.as_deref() {
        None => "mixed",
        Some("homevideos") => "photos",
        k => k.filter(|k| matches!(*k, "movies" | "tvshows" | "music" | "boxsets" | "photos" | "books" | "musicvideos" | "mixed")).or_abort(400)?,
    };
    if Library::first_where(Library::name.eq(name)).await?.is_some() {
        return Err(laravel::abort(400));
    }
    let mut options = body.library_options.unwrap_or_default();
    let infos = options.path_infos.take().unwrap_or_default();
    let mut paths: Vec<String> = Vec::new();
    for path in q.paths.iter().flat_map(|p| larafin_media_source::csv(p)).chain(infos.into_iter().filter_map(|i| i.path)) {
        let path = folder(&path).await?;
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let library = create!(Library { name: name, kind: kind, paths: db::Json(paths), options: Some(serde_json::to_value(options)?) }).await?;
    larafin_libraries::forget_library_children().await?;
    scan(&library, q.refresh_library).await?;
    Ok(NoContent)
}

/// `DELETE /Library/VirtualFolders?name=`
pub async fn destroy(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    by_name(q.name.as_deref().unwrap_or_default()).await?.remove().await?;
    larafin_libraries::forget_library_children().await?;
    Ok(NoContent)
}

/// `POST /Library/VirtualFolders/Name?name=&newName=`
pub async fn rename(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut library = by_name(q.name.as_deref().unwrap_or_default()).await?;
    let new = q.new_name.as_deref().filter(|n| !n.trim().is_empty()).or_abort(400)?;
    if new != library.name && Library::first_where(Library::name.eq(new)).await?.is_some() {
        return Err(laravel::abort(409));
    }
    update!(library { name: new }).await?;
    Ok(NoContent)
}

/// `POST /Library/VirtualFolders`: the options are the client's free-form document, kept as sent.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct NewLibrary {
    library_options: Option<LibraryOptions>,
}

/// `POST /Library/VirtualFolders/LibraryOptions`
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct LibraryOptionsUpdate {
    id: Option<String>,
    library_options: Option<LibraryOptions>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct PathInfo {
    path: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct AddPath {
    #[serde(default)]
    name: String,
    path: Option<String>,
    path_info: Option<PathInfo>,
}

/// `POST /Library/VirtualFolders/Paths` with `{Name, Path}` or `{Name, PathInfo: {Path}}`.
pub async fn add_path(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>, Valid(body): Valid<AddPath>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut library = by_name(&body.name).await?;
    let path = folder(&body.path.or(body.path_info.and_then(|p| p.path)).or_abort(400)?).await?;
    let mut list = paths(&library);
    if !list.contains(&path) {
        list.push(path);
        update!(library { paths: db::Json(list) }).await?;
    }
    scan(&library, q.refresh_library).await?;
    Ok(NoContent)
}

/// `DELETE /Library/VirtualFolders/Paths?name=&path=`
pub async fn remove_path(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut library = by_name(q.name.as_deref().unwrap_or_default()).await?;
    let path = relative(q.path.as_deref().or_abort(400)?)?;
    let list: Vec<String> = paths(&library).into_iter().filter(|p| *p != path).collect();
    update!(library { paths: db::Json(list) }).await?;
    scan(&library, q.refresh_library).await?;
    Ok(NoContent)
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct UpdatePath {
    #[serde(default)]
    name: String,
    path_info: Option<PathInfo>,
}

/// `POST /Library/VirtualFolders/Paths/Update` with `{Name, PathInfo: {Path, NetworkPath}}`: there are no network paths, the path must be the library's.
pub async fn update_path(Authenticated(me): Authenticated<User>, Valid(body): Valid<UpdatePath>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let library = by_name(&body.name).await?;
    let path = relative(&body.path_info.and_then(|p| p.path).or_abort(400)?)?;
    paths(&library).contains(&path).then_some(NoContent).or_abort(404)
}

/// `POST /Library/VirtualFolders/LibraryOptions` with `{Id, LibraryOptions}`: kept as sent, paths aside.
pub async fn options(Authenticated(me): Authenticated<User>, Valid(body): Valid<LibraryOptionsUpdate>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = body.id.as_deref().and_then(larafin_ids::parse_id).or_abort(404)?;
    let mut library = Library::find(id).await?.or_abort(404)?;
    let mut options = body.library_options.unwrap_or_default();
    options.path_infos = None;
    update!(library { options: Some(serde_json::to_value(options)?) }).await?;
    Ok(NoContent)
}
