//! The storage the dashboard reports: the space left on the server's folders and on each library's, and the libraries' physical paths.

use laravel::prelude::*;
use serde::Serialize;

use larafin_db::{AdminPolicy, Library, User};
use larafin_json::Json;

#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct FolderStorage {
    path: String,
    free_space: i64,
    used_space: i64,
    storage_type: Option<String>,
    device_id: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct LibraryStorage {
    id: String,
    name: String,
    folders: Vec<FolderStorage>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Storage {
    program_data_folder: FolderStorage,
    web_folder: FolderStorage,
    image_cache_folder: FolderStorage,
    cache_folder: FolderStorage,
    log_folder: FolderStorage,
    internal_metadata_folder: FolderStorage,
    transcoding_temp_folder: FolderStorage,
    libraries: Vec<LibraryStorage>,
}

/// Free and used bytes of the filesystem holding `path`, as `df -B1` counts them; (-1, -1) when `path` cannot be read.
async fn space(path: &str) -> (i64, i64) {
    let path = path.to_owned();
    // statvfs can block on a stalled network filesystem: off the runtime's workers, and given up after 10 s like `df` was.
    let read = tokio::task::spawn_blocking(move || match rustix::fs::statvfs(path.as_str()) {
        Ok(s) => {
            let bytes = |blocks: u64| i64::try_from(blocks.saturating_mul(s.f_frsize)).unwrap_or(i64::MAX);
            (bytes(s.f_bavail), bytes(s.f_blocks.saturating_sub(s.f_bfree)))
        }
        Err(_) => (-1, -1),
    });
    tokio::time::timeout(std::time::Duration::from_secs(10), read).await.ok().and_then(Result::ok).unwrap_or((-1, -1))
}

/// `GET /System/Info/Storage`
pub async fn storage_info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Storage>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let folder = |path: String, (free, used): (i64, i64)| FolderStorage { path, free_space: free, used_space: used, storage_type: None, device_id: None };
    let local = laravel::config().section::<laravel::config::app::App>().base_path.join("storage").to_string_lossy().into_owned();
    let program = folder(local.clone(), space(&local).await);
    let mut libraries = Vec::new();
    for library in Library::query().order_by(Library::name).get().await? {
        let mut folders = Vec::new();
        for p in library.paths.iter() {
            folders.push(folder(larafin_libraries::shown(p.trim_matches('/')), space(&larafin_db::media_file(p)?.to_string_lossy()).await));
        }
        libraries.push(LibraryStorage { id: library.id.simple().to_string(), name: library.name, folders });
    }
    Ok(Json(Storage { program_data_folder: program.clone(), web_folder: program.clone(), image_cache_folder: program.clone(), cache_folder: program.clone(),
        log_folder: program.clone(), internal_metadata_folder: program.clone(), transcoding_temp_folder: program, libraries }))
}

/// `GET /Library/PhysicalPaths`
pub async fn physical_paths(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<String>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let libraries = Library::query().get().await?;
    Ok(Json(libraries.iter().flat_map(|l| l.paths.iter()).map(|p| larafin_libraries::shown(p.trim_matches('/'))).collect()))
}
