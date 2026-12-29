//! The log files: the list of the `daily` channel's files, and one of them as text.

use laravel::config::filesystems::LocalDisk;
use laravel::prelude::*;
use laravel::storage::{self, Disk};

use larafin_db::{AdminPolicy, User};
use larafin_json::Json;
use larafin_maintenance::{LogFile, entries, folder};
use larafin_media_answers::media;
use larafin_openapi::UseApi;

fn logs() -> laravel::Result<Disk> {
    storage::build(LocalDisk::new(folder()))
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
