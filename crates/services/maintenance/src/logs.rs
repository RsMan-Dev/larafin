//! The log files of the server's folder, listed as Jellyfin lists them.

use std::path::Path;

use laravel::config::app::App;
use laravel::config::logging::Logging;
use laravel::storage::Disk;
use laravel::stream::TryStreamExt;
use serde::Serialize;

pub fn folder() -> std::path::PathBuf {
    let config = laravel::config();
    config.section::<App>().base_path.join(&config.section::<Logging>().path)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LogFile {
    name: String,
    size: u64,
    date_created: Option<String>,
    pub date_modified: Option<String>,
}

/// One file of a disk folder as Jellyfin lists log and font files; `root` is the disk's real path.
async fn file_entry(disk: &Disk, rel: &str, root: &Path) -> Option<LogFile> {
    let date = |t: Option<std::time::SystemTime>| t.and_then(|t| laravel::time::Timestamp::try_from(t).ok()).map(|t| t.to_string());
    // Disk does not expose the creation time, which Jellyfin lists.
    let created = tokio::fs::metadata(root.join(rel)).await.and_then(|m| m.created()).ok();
    let size = disk.size(rel).await.ok()?;
    let modified = disk.last_modified(rel).await.ok().flatten();
    let name = Path::new(rel).file_name()?.to_string_lossy().into_owned();
    Some(LogFile { name, size, date_created: date(created), date_modified: date(modified) })
}

/// The files of a disk folder, as Jellyfin lists them.
pub async fn entries(disk: &Disk, dir: &str, root: &Path) -> Vec<LogFile> {
    let names: Vec<String> = disk.files(dir).try_collect().await.unwrap_or_default();
    let mut list = Vec::new();
    for rel in names {
        list.extend(file_entry(disk, &rel, root).await);
    }
    list
}
