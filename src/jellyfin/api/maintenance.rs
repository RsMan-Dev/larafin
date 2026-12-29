//! Log files, restart and shutdown, as the dashboard drives them.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::app::App;
use laravel::http::NoContent;
use laravel::config::filesystems::LocalDisk;
use laravel::config::logging::Logging;
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::process::Process;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use serde::Serialize;

use crate::jellyfin::media;
use crate::models::User;
use larafin_sockets::Sockets;
use crate::policies::AdminPolicy;

/// Set by `POST /System/Restart`: `main` starts the binary again once the server has stopped.
pub static RESTART: AtomicBool = AtomicBool::new(false);

pub fn restarting() -> bool {
    RESTART.load(Ordering::SeqCst)
}

pub fn folder() -> std::path::PathBuf {
    let config = laravel::config();
    config.section::<App>().base_path.join(&config.section::<Logging>().path)
}

fn logs() -> laravel::Result<Disk> {
    storage::build(LocalDisk::new(folder()))
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LogFile {
    name: String,
    size: u64,
    date_created: Option<String>,
    date_modified: Option<String>,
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

/// `GET /System/Logs`: the files of the `daily` channel, newest first; none when logs go to stderr only.
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<LogFile>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut list = entries(&logs()?, "", &folder()).await;
    list.sort_by(|a, b| b.date_modified.cmp(&a.date_modified));
    Ok(Json(list))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Name {
    name: String,
}

/// `GET /System/Logs/Log?name=`
pub async fn show(Authenticated(me): Authenticated<User>, Query(q): Query<Name>) -> laravel::Result<UseApi<Response, media::Text>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let name = Some(q.name).filter(|n| !n.contains(['/', '\\']) && !n.starts_with('.')).or_abort(404)?;
    let text = logs()?.get(&name).await.ok().or_abort(404)?;
    Ok(text.with_header("content-type", "text/plain; charset=utf-8").into())
}

/// `POST /System/Restart`
pub async fn restart(Authenticated(me): Authenticated<User>, sockets: Inject<Sockets>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    sockets.send_all("ServerRestarting", ());
    RESTART.store(true, Ordering::SeqCst);
    stop()?;
    Ok(NoContent)
}

/// `POST /System/Shutdown`
pub async fn shutdown(Authenticated(me): Authenticated<User>, sockets: Inject<Sockets>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    sockets.send_all("ServerShuttingDown", ());
    stop()?;
    Ok(NoContent)
}

/// The server stops as on SIGTERM, letting requests in progress (this one included) finish.
pub(crate) fn stop() -> laravel::Result<StatusCode> {
    let pid = std::process::id().to_string();
    laravel::task::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let _ = Process::new(["kill", "-TERM", pid.as_str()]).run().await;
    });
    Ok(StatusCode::NO_CONTENT)
}
