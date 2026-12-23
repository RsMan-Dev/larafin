use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::jellyfin::api::providers::enabled;
use crate::jellyfin::api::{metadata, remote_search};
use crate::models::{Item, Library};
use crate::scan;

/// Identifies an item a scan added on TheMovieDb and completes it, as Jellyfin does; a TMDB error only logs.
#[derive(Queueable)]
pub struct IdentifyItem {
    pub item_id: Uuid,
}

#[job(timeout = 30.minutes())]
impl IdentifyItem {
    async fn handle(self, tmdb: Section<Tmdb>, server: Section<Server>) -> laravel::Result<()> {
        match identify(self.item_id, &tmdb, &server).await {
            Ok(()) => {
                Item::query().filter(Item::id.eq(self.item_id)).update().refreshed_at(Some(laravel::now().timestamp())).await?;
            }
            Err(e) => tracing::warn!(item = %self.item_id, error = ?e, "TMDB identification failed"),
        }
        Ok(())
    }
}

/// A movie or series is matched then completed, with its seasons and episodes; a season or episode takes its series' match.
async fn identify(id: Uuid, tmdb: &Tmdb, server: &Server) -> laravel::Result<()> {
    let Some(mut item) = Item::find(id).await? else { return Ok(()) };
    if item.lock_data {
        return Ok(());
    }
    let library = match item.library_id {
        Some(library) => Library::find(library).await?,
        None => None,
    };
    let options = library.and_then(|l| l.options);
    if !enabled(options.as_ref(), &item.kind, "TheMovieDb") {
        return Ok(());
    }
    let language = metadata::library_language(options.as_ref(), server).await?;
    match item.kind.as_str() {
        "Movie" | "Series" => {
            let Some(tmdb_id) = match_id(&item, tmdb, &language).await? else { return Ok(()) };
            let keep = nfo_present(&item).await?;
            let Some(path) = metadata::path(&item.kind) else { return Ok(()) };
            metadata::apply_details(&mut item, tmdb, path, &tmdb_id, language.clone(), false, keep).await?;
            if item.kind == "Series" {
                for mut child in Item::query().filter(Item::series_id.eq(item.id)).get().await? {
                    if enabled(options.as_ref(), &child.kind, "TheMovieDb") && !child.lock_data {
                        let keep = nfo_present(&child).await?;
                        details(&mut child, tmdb, &tmdb_id, language.clone(), keep).await?;
                    }
                }
            }
        }
        "Season" | "Episode" => {
            let series = match item.series_id {
                Some(series) => Item::find(series).await?,
                None => None,
            };
            let Some(series) = series else { return Ok(()) };
            // A new series is matched first: that completes its seasons and episodes, this one included.
            let Some(tmdb_id) = numeric_tmdb(&series) else { return Box::pin(identify(series.id, tmdb, server)).await };
            let keep = nfo_present(&item).await?;
            details(&mut item, tmdb, &tmdb_id, language, keep).await?;
        }
        _ => {}
    }
    Ok(())
}

/// The season or episode details from its series' TMDB id; other kinds have none.
async fn details(item: &mut Item, tmdb: &Tmdb, series_tmdb_id: &str, language: String, keep: bool) -> laravel::Result<()> {
    match item.kind.as_str() {
        "Season" => metadata::season_details(item, tmdb, series_tmdb_id, language, keep).await,
        "Episode" => metadata::episode_details(item, tmdb, series_tmdb_id, language, keep).await,
        _ => Ok(()),
    }
}

/// The item's TMDB id when it is digits only, since it goes into a request path.
fn numeric_tmdb(item: &Item) -> Option<String> {
    item.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit())).cloned()
}

/// The item's TMDB id, else the first TMDB match of its names and year.
async fn match_id(item: &Item, tmdb: &Tmdb, language: &str) -> laravel::Result<Option<String>> {
    if let Some(id) = numeric_tmdb(item) {
        return Ok(Some(id));
    }
    let ids: BTreeMap<String, String> = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    for name in names(item) {
        let (name, year) = scan::title_and_year(&name);
        let info = remote_search::search_info(Some(name), item.year.or(year), ids.clone());
        let found = remote_search::tmdb_search(&item.kind, tmdb, &info, language).await?;
        if let Some(id) = found.first().and_then(|r| r.provider_ids().get("Tmdb").cloned()) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// The names to look the item up by, best first: its own, then its folder's and its file's. A title embedded in the file may
/// be a release name, or wrong. A film straight in the library's folder has no folder of its own.
fn names(item: &Item) -> Vec<String> {
    let mut names = vec![item.name.clone()];
    if let Some(path) = item.path.as_deref().filter(|_| item.kind == "Movie") {
        let parts: Vec<&str> = path.split('/').collect();
        if let [.., _, folder, file] = parts[..] {
            names.extend([folder.to_owned(), file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_owned()]);
        }
    }
    names.dedup();
    names
}

/// Whether the item's NFO file is on the media disk: its values then win over TMDB's.
async fn nfo_present(item: &Item) -> laravel::Result<bool> {
    let Some(path) = item.path.as_deref() else { return Ok(false) };
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let file = path.rsplit('/').next().unwrap_or(path);
    let base = file.rsplit_once('.').map_or(file, |(base, _)| base);
    let candidates = match item.kind.as_str() {
        "Movie" => vec![format!("{dir}/movie.nfo"), format!("{dir}/{base}.nfo")],
        "Series" => vec![format!("{path}/tvshow.nfo")],
        "Episode" => vec![format!("{}.nfo", path.rsplit_once('.').map_or(path, |(stem, _)| stem))],
        _ => return Ok(false),
    };
    let disk = laravel::storage::disk("media")?;
    for candidate in candidates {
        if disk.exists(&candidate).await? {
            return Ok(true);
        }
    }
    Ok(false)
}
