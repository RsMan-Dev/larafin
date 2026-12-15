//! Library administration as jellyfin-web's dashboard calls it: virtual folders and the folder browser.
//! Paths are shown as Jellyfin's `/media/...` and stored relative to the `media` disk.

use crate::openapi::UseApi;
use laravel::validation::{Valid, ValidatesRequest};
use laravel::db;
use laravel::model::{create, update};
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::storage;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::jellyfin::api::startup::open;
use crate::jellyfin::configuration::LibraryOptions;
use crate::jellyfin::resources;
use crate::jobs::ScanLibrary;
use crate::models::{Library, User};
use crate::policies::AdminPolicy;

/// The media disk as clients see it: Jellyfin's own folder for it, so paths read the same after a move.
fn root() -> String {
    crate::jellyfin::name_id::media_root()
}

/// `{root}/a/b` as `a/b`; anything outside the media disk is refused.
pub(crate) fn relative(path: &str) -> laravel::Result<String> {
    let path = path.trim_end_matches('/');
    let root = root();
    let rest = if path == root { "" } else { path.strip_prefix(&root).and_then(|p| p.strip_prefix('/')).or_abort(400)? };
    if rest.split('/').any(|s| s == "..") {
        return Err(laravel::abort(400));
    }
    Ok(rest.to_owned())
}

/// A library folder as stored; as Jellyfin, a folder that does not exist is refused.
async fn folder(path: &str) -> laravel::Result<String> {
    let path = relative(path)?;
    if !path.is_empty() && !storage::disk("media")?.directory_exists(&path).await? {
        return Err(laravel::abort(400));
    }
    Ok(path)
}

pub(crate) fn shown(path: &str) -> String {
    if path.is_empty() { root() } else { format!("{}/{path}", root()) }
}

fn paths(library: &Library) -> Vec<String> {
    library.paths.to_vec()
}

async fn by_name(name: &str) -> laravel::Result<Library> {
    Library::first_where(Library::name.eq(name)).await?.or_abort(404)
}

async fn scan(library: &Library, refresh: bool) -> laravel::Result<()> {
    if refresh {
        ScanLibrary { library_id: library.id }.dispatch().await?;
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
        let primary_image_item_id = super::images::cover(l.id).await?.is_some().then(|| l.id.simple().to_string());
        let refresh_status = refresh_status(l).await?;
        folders.push(VirtualFolder { name: l.name.clone(), locations, collection_type, library_options: options, item_id: l.id.simple().to_string(), primary_image_item_id, refresh_status });
    }
    Ok(Json(folders))
}

/// Jellyfin's `RefreshStatus`: `Active` while the library scans, `Queued` while a scan waits, else `Idle`.
// shortcut: no RefreshProgress, the scan does not count its files; clients see Active without a percentage.
async fn refresh_status(library: &Library) -> laravel::Result<&'static str> {
    if crate::jobs::scan_library::scanning(library.id).await? {
        return Ok("Active");
    }
    let payloads: Vec<String> = db::table("jobs").pluck("payload").await?;
    let queued = payloads.iter().any(|p| p.contains("ScanLibrary") && p.contains(&library.id.to_string()));
    Ok(if queued { "Queued" } else { "Idle" })
}

/// A library's options as Jellyfin reports them: its defaults, then what the client sent, its paths and type lists.
pub(crate) fn reported(l: &Library, locations: &[String]) -> laravel::Result<LibraryOptions> {
    // Value: the library options are the client's free-form document, kept as sent.
    let mut options = defaults();
    if let (Some(all), Some(Value::Object(sent))) = (options.as_object_mut(), l.options.clone()) { all.extend(sent); }
    // Jellyfin writes JSON with WhenWritingNull: absent options are omitted, not null.
    if let Some(all) = options.as_object_mut() { all.retain(|_, v| !v.is_null()); }
    let path_infos: Vec<ShownPath> = locations.iter().map(|p| ShownPath { path: p.clone() }).collect();
    options["PathInfos"] = serde_json::to_value(path_infos)?;
    // shortcut: only the entries the client sent get the TypeOptions() default lists, not one per content type, upgrade when types are modelled
    let type_options: Option<Vec<TypeOption>> = serde_json::from_value(options["TypeOptions"].take())?;
    options["TypeOptions"] = serde_json::to_value(type_options.unwrap_or_default())?;
    Ok(serde_json::from_value(options)?)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct ShownPath {
    path: String,
}

/// A `TypeOptions` entry: the fetcher lists are empty when the client sent none or null; other keys pass through.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TypeOption {
    #[serde(default, deserialize_with = "or_empty")]
    metadata_fetchers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    metadata_fetcher_order: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_fetchers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_fetcher_order: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    image_options: Vec<Value>,
    #[serde(default, deserialize_with = "or_empty")]
    similar_item_providers: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    similar_item_provider_order: Vec<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

fn or_empty<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

/// Jellyfin's `LibraryOptions` constructor: what a library reports for every key the client never sent.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Defaults {
    enabled: bool,
    enable_photos: bool,
    enable_realtime_monitor: bool,
    #[serde(rename = "EnableLUFSScan")]
    enable_lufs_scan: bool,
    enable_chapter_image_extraction: bool,
    extract_chapter_images_during_library_scan: bool,
    enable_trickplay_image_extraction: bool,
    extract_trickplay_images_during_library_scan: bool,
    save_local_metadata: bool,
    enable_internet_providers: bool,
    enable_automatic_series_grouping: bool,
    enable_embedded_titles: bool,
    enable_embedded_extras_titles: bool,
    enable_embedded_episode_infos: bool,
    automatic_refresh_interval_days: i32,
    preferred_metadata_language: Option<String>,
    metadata_country_code: Option<String>,
    season_zero_display_name: &'static str,
    metadata_savers: Option<Vec<String>>,
    disabled_local_metadata_readers: [&'static str; 0],
    local_metadata_reader_order: Option<Vec<String>>,
    disabled_subtitle_fetchers: [&'static str; 0],
    subtitle_fetcher_order: [&'static str; 0],
    disabled_media_segment_providers: [&'static str; 0],
    media_segment_provider_order: [&'static str; 0],
    skip_subtitles_if_embedded_subtitles_present: bool,
    skip_subtitles_if_audio_track_matches: bool,
    subtitle_download_languages: Option<Vec<String>>,
    require_perfect_subtitle_match: bool,
    save_subtitles_with_media: bool,
    save_lyrics_with_media: bool,
    save_trickplay_with_media: bool,
    disabled_lyric_fetchers: [&'static str; 0],
    lyric_fetcher_order: [&'static str; 0],
    prefer_nonstandard_artists_tag: bool,
    use_custom_tag_delimiters: bool,
    custom_tag_delimiters: [&'static str; 4],
    delimiter_whitelist: [&'static str; 0],
    automatically_add_to_collection: bool,
    allow_embedded_subtitles: &'static str,
}

fn defaults() -> Value {
    serde_json::to_value(Defaults {
        enabled: true, enable_photos: true, enable_realtime_monitor: false, enable_lufs_scan: false, enable_chapter_image_extraction: false,
        extract_chapter_images_during_library_scan: false, enable_trickplay_image_extraction: false, extract_trickplay_images_during_library_scan: false,
        save_local_metadata: false, enable_internet_providers: false, enable_automatic_series_grouping: true, enable_embedded_titles: false,
        enable_embedded_extras_titles: false, enable_embedded_episode_infos: false, automatic_refresh_interval_days: 0, preferred_metadata_language: None,
        metadata_country_code: None, season_zero_display_name: "Specials", metadata_savers: None, disabled_local_metadata_readers: [], local_metadata_reader_order: None,
        disabled_subtitle_fetchers: [], subtitle_fetcher_order: [], disabled_media_segment_providers: [], media_segment_provider_order: [],
        skip_subtitles_if_embedded_subtitles_present: false, skip_subtitles_if_audio_track_matches: true, subtitle_download_languages: None,
        require_perfect_subtitle_match: true, save_subtitles_with_media: true, save_lyrics_with_media: false, save_trickplay_with_media: false,
        disabled_lyric_fetchers: [], lyric_fetcher_order: [], prefer_nonstandard_artists_tag: false, use_custom_tag_delimiters: false,
        custom_tag_delimiters: ["/", "|", ";", "\\"], delimiter_whitelist: [], automatically_add_to_collection: false, allow_embedded_subtitles: "AllowAll",
    })
    .unwrap_or_default()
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
    for path in q.paths.iter().flat_map(|p| resources::csv(p)).chain(infos.into_iter().filter_map(|i| i.path)) {
        let path = folder(&path).await?;
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let library = create!(Library { name: name, kind: kind, paths: db::Json(paths), options: Some(serde_json::to_value(options)?) }).await?;
    super::items::forget_library_children().await?;
    scan(&library, q.refresh_library).await?;
    Ok(NoContent)
}

/// `DELETE /Library/VirtualFolders?name=`
pub async fn destroy(Authenticated(me): Authenticated<User>, Query(q): Query<VirtualFolderQuery>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    by_name(q.name.as_deref().unwrap_or_default()).await?.remove().await?;
    super::items::forget_library_children().await?;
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
pub struct PathInfo {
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
    let id = body.id.as_deref().and_then(crate::jellyfin::resources::parse_id).or_abort(404)?;
    let mut library = Library::find(id).await?.or_abort(404)?;
    let mut options = body.library_options.unwrap_or_default();
    options.path_infos = None;
    update!(library { options: Some(serde_json::to_value(options)?) }).await?;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Browse {
    path: Option<String>,
    #[serde(default)]
    include_files: bool,
    #[serde(default)]
    include_directories: bool,
}

/// `GET /Environment/DirectoryContents?path=`: the folders (and files, if asked) of any folder, as Jellyfin lists them.
pub async fn contents(Query(q): Query<Browse>, request: Request) -> laravel::Result<Json<Vec<Entry>>> {
    open(&request).await?;
    let dir = q.path.or_abort(400)?;
    // Jellyfin lists nothing for a bare `\\server` share path.
    if dir.starts_with(r"\\") && dir.rfind('\\') == Some(1) {
        return Ok(Json(Vec::new()));
    }
    Ok(Json(laravel::task::spawn_blocking(move || list(&dir, q.include_directories, q.include_files)).await??))
}

/// The folders of `dir` and, if asked, its files, sorted by full path.
fn list(dir: &str, directories: bool, files: bool) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let is_dir = path.is_dir();
        if (is_dir && directories) || (!is_dir && files) {
            entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), path: path.to_string_lossy().into_owned(), kind: if is_dir { "Directory" } else { "File" } });
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// A folder or file under `/media` as the folder browser lists it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    name: String,
    path: String,
    #[serde(rename = "Type")]
    kind: &'static str,
}

/// `GET /Environment/Drives`: the mounted file systems .NET's `DriveInfo` lists on Linux, as Jellyfin's `GetDrives`.
pub async fn drives(request: Request) -> laravel::Result<Json<Vec<Entry>>> {
    open(&request).await?;
    Ok(Json(laravel::task::spawn_blocking(mounts).await??))
}

/// The mount points of `/proc/self/mounts`, minus pseudo, optical and RAM file systems, each once.
fn mounts() -> std::io::Result<Vec<Entry>> {
    const SKIPPED: &[&str] = &["proc", "sysfs", "tmpfs", "devtmpfs", "devpts", "overlay", "squashfs", "securityfs", "debugfs", "tracefs", "pstore", "bpf", "mqueue", "hugetlbfs", "autofs", "fusectl", "configfs", "nsfs", "binfmt_misc", "ramfs", "efivarfs", "iso9660", "udf"];
    let mut entries: Vec<Entry> = Vec::new();
    for line in std::fs::read_to_string("/proc/self/mounts")?.lines() {
        let mut fields = line.split_whitespace();
        let (Some(_), Some(point), Some(kind)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let point = unescape(point);
        if SKIPPED.contains(&kind) || kind.starts_with("cgroup") || entries.iter().any(|e| e.path == point) || !std::path::Path::new(&point).exists() {
            continue;
        }
        entries.push(Entry { name: point.clone(), path: point, kind: "Directory" });
    }
    Ok(entries)
}

/// The octal escapes `/proc/self/mounts` writes for spaces, tabs, newlines and backslashes.
fn unescape(field: &str) -> String {
    let mut out = String::new();
    let mut rest = field;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        match rest.get(at + 1..at + 4).and_then(|oct| u8::from_str_radix(oct, 8).ok()) {
            Some(byte) => {
                out.push(byte as char);
                rest = &rest[at + 4..];
            }
            None => {
                out.push('\\');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Browser {
    path: Option<String>,
}

/// `GET /Environment/DefaultDirectoryBrowser`: Jellyfin names no default folder.
pub async fn default_browser(request: Request) -> laravel::Result<Json<Browser>> {
    open(&request).await?;
    Ok(Json(Browser { path: None }))
}

/// `GET /Environment/ParentPath?path=`: Jellyfin's `Path.GetDirectoryName` with its UNC fallback; null at the top.
pub async fn parent(Query(q): Query<Browse>, request: Request) -> laravel::Result<Json<Option<String>>> {
    open(&request).await?;
    Ok(Json(parent_of(&q.path.or_abort(400)?)))
}

fn parent_of(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => Some("/".to_owned()),
        Some((head, _)) => Some(head.to_owned()),
        None if path.starts_with('\\') => {
            let parent = &path[..path.rfind('\\')?];
            (!parent.trim_start_matches('\\').trim().is_empty()).then(|| parent.to_owned())
        }
        None => None,
    }
}

/// `POST /Environment/ValidatePath` with `{Path, IsFile, ValidateWritable}`: 404 when it is missing, 500 when it can't be written.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ValidatePath {
    path: Option<String>,
    is_file: Option<bool>,
    #[serde(default)]
    validate_writable: bool,
}

impl ValidatesRequest for ValidatePath {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        open(request).await?;
        Ok(true)
    }
}

pub async fn validate(Valid(body): Valid<ValidatePath>) -> laravel::Result<UseApi<StatusCode, NoContent>> {
    let found = laravel::task::spawn_blocking(move || exists(body.path.as_deref(), body.is_file, body.validate_writable)).await??;
    Ok((if found { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }).into())
}

/// Whether `path` is the kind of entry asked for; with `writable`, a probe file must be creatable in it.
fn exists(path: Option<&str>, is_file: Option<bool>, writable: bool) -> std::io::Result<bool> {
    let Some(path) = path.map(std::path::Path::new) else { return Ok(false) };
    let found = match is_file {
        Some(true) => path.is_file(),
        Some(false) => path.is_dir(),
        None => path.is_file() || path.is_dir(),
    };
    if found && is_file.is_none() && writable {
        let probe = path.join(laravel::str::uuid().simple().to_string());
        std::fs::write(&probe, "")?;
        std::fs::remove_file(&probe)?;
    }
    Ok(found)
}
