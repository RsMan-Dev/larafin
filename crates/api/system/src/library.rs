//! The library refresh and the notices that a title or a file changed: each rescans the libraries it touches.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_db::{AdminPolicy, Library, User};

/// `POST /Library/Refresh`: queues a scan of every library, for administrators.
pub async fn refresh_libraries(user: Authenticated<User>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    for library in Library::query().get().await? {
        larafin_jobs::dispatch_once(library.id).await?;
    }
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalIds {
    tvdb_id: Option<String>,
    tmdb_id: Option<String>,
    imdb_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MediaUpdates {
    updates: Vec<MediaUpdate>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct MediaUpdate {
    path: Option<String>,
}

/// `POST /Library/Series/Added|Updated`: rescans the libraries holding the show with this TVDB id.
pub async fn series_updated(Authenticated(_): Authenticated<User>, Query(q): Query<ExternalIds>) -> laravel::Result<NoContent> {
    rescan_matching("Series", &[("Tvdb", q.tvdb_id)]).await
}

/// `POST /Library/Movies/Added|Updated`: IMDb id first, else TMDb id, as Jellyfin.
pub async fn movies_updated(Authenticated(_): Authenticated<User>, Query(q): Query<ExternalIds>) -> laravel::Result<NoContent> {
    let imdb = q.imdb_id.filter(|v| !v.trim().is_empty());
    let by = if imdb.is_some() { ("Imdb", imdb) } else { ("Tmdb", q.tmdb_id) };
    rescan_matching("Movie", &[by]).await
}

/// `POST /Library/Media/Updated`: rescans the libraries holding each reported path.
pub async fn media_updated(Authenticated(_): Authenticated<User>, Valid(body): Valid<MediaUpdates>) -> laravel::Result<NoContent> {
    let paths = body.updates.into_iter().map(|u| u.path.or_abort(400)).collect::<laravel::Result<Vec<_>>>()?;
    rescan_paths(&paths).await
}

async fn rescan_matching(kind: &str, ids: &[(&str, Option<String>)]) -> laravel::Result<NoContent> {
    let [(provider, Some(id))] = ids else { return Ok(NoContent) };
    if id.trim().is_empty() {
        return Ok(NoContent);
    }
    let paths = larafin_db::Item::query().filter(larafin_db::Item::kind.eq(kind)).get().await?.into_iter()
        .filter(|i| i.provider_ids.as_ref().and_then(|p| p.get(*provider)).is_some_and(|v| v.eq_ignore_ascii_case(id)))
        .filter_map(|i| i.path)
        .collect::<Vec<_>>();
    rescan_paths(&paths).await
}

async fn rescan_paths(paths: &[String]) -> laravel::Result<NoContent> {
    for library in Library::query().get().await? {
        if paths.iter().any(|p| library.paths.iter().any(|root| std::path::Path::new(p).starts_with(root))) {
            larafin_jobs::dispatch_once(library.id).await?;
        }
    }
    Ok(NoContent)
}
