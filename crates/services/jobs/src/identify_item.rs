//! Identifies the items a scan added on TheMovieDb: the match of a movie or series, then the details of its seasons and episodes.

use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use larafin_db::{Item, Library};
use larafin_metadata::enabled;
use larafin_settings::{Server, Tmdb};

/// Identifies an item a scan added on TheMovieDb and completes it, as Jellyfin does; a TMDB error only logs.
#[derive(Queueable)]
pub struct IdentifyItem {
    pub item_id: Uuid,
}

#[job(name = "app::jobs::identify_item::IdentifyItem", timeout = 30.minutes())]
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
    let language = larafin_metadata::library_language(options.as_ref()).await?;
    match item.kind.as_str() {
        "Movie" | "Series" => {
            let Some(tmdb_id) = match_id(&item, tmdb, &language).await? else { return Ok(()) };
            let keep = nfo_present(&item).await?;
            let Some(path) = larafin_metadata::path(&item.kind) else { return Ok(()) };
            larafin_metadata::apply_details(&mut item, tmdb, path, &tmdb_id, language.clone(), false, keep).await?;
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
        "Season" => larafin_metadata::season_details(item, tmdb, series_tmdb_id, language, keep).await,
        "Episode" => larafin_metadata::episode_details(item, tmdb, series_tmdb_id, language, keep).await,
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
    if let Some((name, country)) = country_of(&item.name).filter(|_| item.kind == "Series") {
        // Its folder has the English title; its files often the one the show has at home.
        for name in [title_on_files(item.id).await?.as_deref(), Some(name)].into_iter().flatten() {
            if let Some(id) = of_country(name, country, tmdb, language).await? {
                return Ok(Some(id));
            }
        }
        return Ok(None);
    }
    let ids: BTreeMap<String, String> = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    for name in names(item) {
        let (name, year) = larafin_scan::title_and_year(&name);
        // The year written beside a name goes before the item's, which may come from another name ("Blade Runner 2049").
        let info = larafin_metadata::search_info(Some(name), year.or(item.year), ids.clone());
        let found = larafin_metadata::tmdb_search(&item.kind, tmdb, &info, language).await?;
        if let Some(id) = found.first().and_then(|r| r.provider_ids().get("Tmdb").cloned()) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// A series named with its country, "Top Chef (FR)": the first TMDB match of the name that comes from there. Without one,
/// nothing: the first match of the bare name is another country's show.
async fn of_country(name: &str, country: &str, tmdb: &Tmdb, language: &str) -> laravel::Result<Option<String>> {
    let query = [("query", name.to_owned()), ("language", language.to_owned())];
    let found = larafin_metadata::fetch(tmdb, "search/tv", &query).await?;
    let from = |show: &serde_json::Value| show["origin_country"].as_array().is_some_and(|list| list.iter().any(|c| c == country));
    Ok(found["results"].as_array().into_iter().flatten().find(|show| from(show)).map(|show| show["id"].to_string()))
}

/// The show's title as the file of one of its episodes has it, before its number: "En.Therapie.S01E01.VOF" gives "En Therapie".
async fn title_on_files(series: Uuid) -> laravel::Result<Option<String>> {
    let episode = Item::query().filter(Item::series_id.eq(series) & Item::kind.eq("Episode") & !Item::path.is_null()).order_by(Item::path).first().await?;
    let Some(path) = episode.and_then(|episode| episode.path) else { return Ok(None) };
    let file = path.rsplit('/').next().unwrap_or(&path);
    let number = file.as_bytes().windows(3).position(|w| matches!(w[0], b's' | b'S') && w[1].is_ascii_digit() && w[2].is_ascii_digit());
    let title = number.and_then(|at| file.get(..at)).map(|title| title.replace(['.', '_'], " ").trim_matches([' ', '-']).to_owned());
    Ok(title.filter(|title| !title.is_empty()))
}

/// The name and the country of "Name (CC)"; the United Kingdom is GB for TMDB.
fn country_of(name: &str) -> Option<(&str, &str)> {
    let (title, rest) = name.trim_end().rsplit_once('(')?;
    let code = rest.strip_suffix(')').filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))?;
    Some((title.trim_end(), if code == "UK" { "GB" } else { code }))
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
