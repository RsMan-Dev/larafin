//! Log files, restart and shutdown, as the dashboard drives them.

use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::app::App;
use laravel::config::logging::Logging;
use laravel::prelude::*;
use laravel::process::Process;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::models::User;
use crate::policies::AdminPolicy;

/// Set by `POST /System/Restart`: `main` starts the binary again once the server has stopped.
pub static RESTART: AtomicBool = AtomicBool::new(false);

pub fn restarting() -> bool {
    RESTART.load(Ordering::SeqCst)
}

fn folder() -> std::path::PathBuf {
    let config = laravel::config();
    config.section::<App>().base_path.join(&config.section::<Logging>().path)
}

/// One file of a directory as Jellyfin lists log and font files.
pub fn file_entry(entry: std::fs::DirEntry) -> Option<Value> {
    let meta = entry.metadata().ok().filter(|m| m.is_file())?;
    let date = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| laravel::time::Timestamp::try_from(t).ok()).map(|t| t.to_string());
    Some(json!({ "name": entry.file_name().to_string_lossy(), "size": meta.len(), "date_created": date(meta.created()), "date_modified": date(meta.modified()) }))
}

/// `GET /System/Logs`: the files of the `daily` channel, newest first; none when logs go to stderr only.
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut list: Vec<Value> = std::fs::read_dir(folder()).into_iter().flatten().flatten().filter_map(file_entry).collect();
    list.sort_by(|a, b| b["date_modified"].as_str().cmp(&a["date_modified"].as_str()));
    Ok(Json(Pascal(list)))
}

#[laravel::query]
pub struct Name {
    name: String,
}

/// `GET /System/Logs/Log?name=`
pub async fn show(Authenticated(me): Authenticated<User>, Query(q): Query<Name>) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let name = Some(q.name).filter(|n| !n.contains(['/', '\\']) && !n.starts_with('.')).or_abort(404)?;
    let text = tokio::fs::read(folder().join(name)).await.ok().or_abort(404)?;
    Ok(text.with_header("content-type", "text/plain; charset=utf-8"))
}

/// `POST /System/Restart`
pub async fn restart(Authenticated(me): Authenticated<User>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    RESTART.store(true, Ordering::SeqCst);
    stop()
}

/// `POST /System/Shutdown`
pub async fn shutdown(Authenticated(me): Authenticated<User>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    stop()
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
