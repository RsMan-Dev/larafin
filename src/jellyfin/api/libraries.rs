//! Library administration as jellyfin-web's dashboard calls it: virtual folders and the folder browser.
//! Paths are shown as Jellyfin's `/media/...` and stored relative to the `media` disk.

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::stream::TryStreamExt;
use serde::Serialize;
use serde_json::{Value, json};

use crate::jobs::ScanLibrary;
use crate::models::{Library, User};
use crate::policies::AdminPolicy;

const ROOT: &str = "/media";

/// `/media/a/b` as `a/b`; anything outside the media disk is refused.
fn relative(path: &str) -> laravel::Result<String> {
    let path = path.trim_end_matches('/');
    let rest = if path == ROOT { "" } else { path.strip_prefix("/media/").or_abort(400)? };
    if rest.split('/').any(|s| s == "..") {
        return Err(laravel::abort(400));
    }
    Ok(rest.to_owned())
}

fn shown(path: &str) -> String {
    if path.is_empty() { ROOT.to_owned() } else { format!("{ROOT}/{path}") }
}

fn paths(library: &Library) -> Vec<String> {
    library.paths.to_vec()
}

async fn by_name(name: &str) -> laravel::Result<Library> {
    Library::first_where(Library::name.eq(name)).await?.or_abort(404)
}

async fn scan(library: &Library, refresh: Option<bool>) -> laravel::Result<()> {
    if refresh.unwrap_or(false) {
        ScanLibrary { library_id: library.id }.dispatch().await?;
    }
    Ok(())
}

#[laravel::query]
pub struct Folder {
    name: Option<String>,
    new_name: Option<String>,
    collection_type: Option<String>,
    paths: Option<String>,
    path: Option<String>,
    refresh_library: Option<bool>,
}

/// `GET /Library/VirtualFolders`
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<VirtualFolder>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let libraries = Library::query().order_by(Library::name).get().await?;
    Ok(Json(libraries.iter().map(|l| {
        let locations: Vec<String> = paths(l).iter().map(|p| shown(p)).collect();
        // Value: the library options are the client's free-form document, kept as sent.
        let mut options = l.options.clone().unwrap_or_else(|| json!({}));
        options["PathInfos"] = json!(locations.iter().map(|p| json!({ "Path": p })).collect::<Vec<_>>());
        // shortcut: only the entries the client sent get the similar-provider lists, not one per content type, upgrade when types are modelled
        if options["TypeOptions"].is_null() { options["TypeOptions"] = json!([]); }
        for t in options["TypeOptions"].as_array_mut().into_iter().flatten() {
            for key in ["SimilarItemProviders", "SimilarItemProviderOrder"] { if t[key].is_null() { t[key] = json!([]); } }
        }
        VirtualFolder { name: l.name.clone(), locations, collection_type: l.kind.clone(), library_options: options, item_id: l.id.simple().to_string(), primary_image_item_id: l.id.simple().to_string(), refresh_status: "Idle" }
    }).collect()))
}

/// A library as the dashboard lists it; `library_options` is the client's document, kept as sent.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct VirtualFolder {
    name: String,
    locations: Vec<String>,
    collection_type: String,
    library_options: Value,
    item_id: String,
    primary_image_item_id: String,
    refresh_status: &'static str,
}

/// `POST /Library/VirtualFolders?name=&collectionType=&paths=`: options may also carry the paths.
pub async fn store(Authenticated(me): Authenticated<User>, Query(q): Query<Folder>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // Value: the library options are the client's free-form document, kept as sent.
    let body: Value = request.parse().unwrap_or_default();
    let name = q.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).or_abort(400)?;
    let kind = q.collection_type.as_deref().filter(|k| matches!(*k, "movies" | "tvshows" | "music" | "boxsets")).or_abort(400)?;
    if Library::first_where(Library::name.eq(name)).await?.is_some() {
        return Err(laravel::abort(400));
    }
    let mut options = body["LibraryOptions"].clone();
    let infos = options["PathInfos"].as_array().cloned().unwrap_or_default();
    let mut paths: Vec<String> = q.paths.iter().flat_map(|p| p.split(',')).filter(|p| !p.is_empty()).map(relative).collect::<laravel::Result<_>>()?;
    for info in infos.iter().filter_map(|i| i["Path"].as_str()) {
        paths.push(relative(info)?);
    }
    paths.dedup();
    if let Some(o) = options.as_object_mut() {
        o.remove("PathInfos");
    }
    let library = create!(Library { name: name, kind: kind, paths: db::Json(paths), options: options.is_object().then_some(options) }).await?;
    scan(&library, q.refresh_library).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /Library/VirtualFolders?name=`
pub async fn destroy(Authenticated(me): Authenticated<User>, Query(q): Query<Folder>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    by_name(q.name.as_deref().unwrap_or_default()).await?.remove().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Library/VirtualFolders/Name?name=&newName=`
pub async fn rename(Authenticated(me): Authenticated<User>, Query(q): Query<Folder>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut library = by_name(q.name.as_deref().unwrap_or_default()).await?;
    let new = q.new_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).or_abort(400)?;
    if new != library.name && Library::first_where(Library::name.eq(new)).await?.is_some() {
        return Err(laravel::abort(409));
    }
    update!(library { name: new }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct PathInfo {
    path: Option<String>,
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct AddPath {
    name: Option<String>,
    path: Option<String>,
    path_info: Option<PathInfo>,
}

/// `POST /Library/VirtualFolders/Paths` with `{Name, Path}` or `{Name, PathInfo: {Path}}`.
pub async fn add_path(Authenticated(me): Authenticated<User>, Query(q): Query<Folder>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: AddPath = request.parse()?;
    let mut library = by_name(body.name.as_deref().unwrap_or_default()).await?;
    let path = relative(&body.path.or(body.path_info.and_then(|p| p.path)).or_abort(400)?)?;
    let mut list = paths(&library);
    if !list.contains(&path) {
        list.push(path);
        update!(library { paths: db::Json(list) }).await?;
    }
    scan(&library, q.refresh_library).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /Library/VirtualFolders/Paths?name=&path=`
pub async fn remove_path(Authenticated(me): Authenticated<User>, Query(q): Query<Folder>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut library = by_name(q.name.as_deref().unwrap_or_default()).await?;
    let path = relative(q.path.as_deref().or_abort(400)?)?;
    let list: Vec<String> = paths(&library).into_iter().filter(|p| *p != path).collect();
    update!(library { paths: db::Json(list) }).await?;
    scan(&library, q.refresh_library).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct UpdatePath {
    name: Option<String>,
    path_info: Option<PathInfo>,
}

/// `POST /Library/VirtualFolders/Paths/Update` with `{Name, PathInfo: {Path, NetworkPath}}`: there are no network paths, the path must be the library's.
pub async fn update_path(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: UpdatePath = request.parse()?;
    let library = by_name(body.name.as_deref().unwrap_or_default()).await?;
    let path = relative(&body.path_info.and_then(|p| p.path).or_abort(400)?)?;
    paths(&library).contains(&path).then_some(StatusCode::NO_CONTENT).or_abort(404)
}

/// `POST /Library/{Media,Movies,Series}/{Added,Updated}`: another program changed files, scan every library.
pub async fn changed(Authenticated(me): Authenticated<User>, Params((kind, change)): Params<(String, String)>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if !["media", "movies", "series"].contains(&kind.as_str()) || !["added", "updated"].contains(&change.as_str()) {
        return Err(laravel::abort(404));
    }
    super::tasks::start("scan").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /Library/VirtualFolders/LibraryOptions` with `{Id, LibraryOptions}`: kept as sent, paths aside.
pub async fn options(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: Value = request.parse()?;
    let id = body["Id"].as_str().and_then(crate::jellyfin::resources::parse_id).or_abort(404)?;
    let mut library = Library::find(id).await?.or_abort(404)?;
    let mut options = body["LibraryOptions"].clone();
    if let Some(o) = options.as_object_mut() {
        o.remove("PathInfos");
    }
    update!(library { options: Some(options) }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /Libraries/AvailableOptions`: no metadata fetchers or savers to choose from.
pub async fn available_options(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<AvailableOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(AvailableOptions { metadata_savers: vec![], metadata_readers: vec![], subtitle_fetchers: vec![], lyric_fetchers: vec![], media_segment_providers: vec![], type_options: vec![] }))
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AvailableOptions {
    metadata_savers: Vec<String>,
    metadata_readers: Vec<String>,
    subtitle_fetchers: Vec<String>,
    lyric_fetchers: Vec<String>,
    media_segment_providers: Vec<String>,
    type_options: Vec<String>,
}

#[laravel::query]
pub struct Browse {
    path: Option<String>,
    include_files: Option<bool>,
    include_directories: Option<bool>,
}

/// `GET /Environment/DirectoryContents?path=`: folders (and files if asked) under `/media`.
pub async fn contents(Authenticated(me): Authenticated<User>, Query(q): Query<Browse>) -> laravel::Result<Json<Vec<Entry>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let dir = relative(q.path.as_deref().unwrap_or(ROOT))?;
    let disk = storage::disk("media")?;
    let mut entries = Vec::new();
    if q.include_directories.unwrap_or(true) {
        let dirs: Vec<String> = disk.directories(&dir).try_collect().await?;
        entries.extend(dirs.into_iter().map(|d| (d, "Directory")));
    }
    if q.include_files.unwrap_or(false) {
        let files: Vec<String> = disk.files(&dir).try_collect().await?;
        entries.extend(files.into_iter().map(|f| (f, "File")));
    }
    entries.sort();
    Ok(Json(entries.iter().map(|(p, kind)| Entry { name: p.rsplit('/').next().unwrap_or(p).to_owned(), path: shown(p), kind }).collect()))
}

/// A folder or file under `/media` as the folder browser lists it.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    name: String,
    path: String,
    #[serde(rename = "Type")]
    kind: &'static str,
}

/// `GET /Environment/Drives`: the media root is the only drive.
pub async fn drives(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<Entry>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(vec![Entry { name: ROOT.to_owned(), path: ROOT.to_owned(), kind: "Directory" }]))
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Browser {
    path: &'static str,
}

pub async fn default_browser(Authenticated(_): Authenticated<User>) -> Json<Browser> {
    Json(Browser { path: ROOT })
}

/// `GET /Environment/ParentPath?path=`: null at the media root.
pub async fn parent(Authenticated(_): Authenticated<User>, Query(q): Query<Browse>) -> laravel::Result<Json<Option<String>>> {
    let dir = relative(q.path.as_deref().or_abort(400)?)?;
    Ok(Json((!dir.is_empty()).then(|| shown(dir.rsplit_once('/').map_or("", |(p, _)| p)))))
}

/// `POST /Environment/ValidatePath` with `{Path, IsFile}`: 404 when it does not exist.
#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct ValidatePath {
    path: Option<String>,
    #[serde(default)]
    is_file: bool,
}

pub async fn validate(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: ValidatePath = request.parse()?;
    let path = relative(&body.path.or_abort(400)?)?;
    let disk = storage::disk("media")?;
    let found = if body.is_file { disk.exists(&path).await? } else { path.is_empty() || disk.directory_exists(&path).await? };
    Ok(if found { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND })
}
