use laravel::http::client;
use serde::Deserialize;

use larafin_metadata::{RemoteSearchResult, SearchInfo, id, premiere};

const OMDB_URL: &str = "https://www.omdbapi.com";

const OMDB_KEY: &str = "2c9d9507";

/// OMDb's "25 May 1979" as the UTC premiere date.
fn released(date: &str) -> Option<String> {
    let mut parts = date.split_whitespace();
    let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| month.starts_with(m))? + 1;
    premiere(&format!("{year}-{month}-{day}"))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Omdb {
    response: String,
    search: Vec<OmdbTitle>,
    #[serde(flatten)]
    title: OmdbTitle,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct OmdbTitle {
    title: Option<String>,
    #[serde(rename = "imdbID")]
    imdb_id: Option<String>,
    year: Option<String>,
    released: Option<String>,
    poster: Option<String>,
}

async fn omdb_get(query: &[(&str, String)]) -> laravel::Result<Omdb> {
    let response = client::get(OMDB_URL).query(query).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    response.json::<Omdb>().map_err(|_| laravel::abort(502))
}

/// The Open Movie Database matches: by its IMDb id, else by name and year.
pub(crate) async fn omdb_search(kind: &str, info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let mut query: Vec<(&str, String)> = vec![("apikey", OMDB_KEY.into()), ("plot", "full".into()), ("r", "json".into())];
    if let Some(imdb) = id(&info.provider_ids, "Imdb") {
        query.push(("i", imdb.into()));
        let found = omdb_get(&query).await?;
        return Ok(if found.response == "True" { vec![omdb_result(&found.title)] } else { vec![] });
    }
    let Some(name) = info.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { return Ok(vec![]) };
    query.push(("s", name.into()));
    if let Some(year) = info.year {
        query.push(("y", year.to_string()));
    }
    query.push(("type", (if kind == "Series" { "series" } else { "movie" }).into()));
    let found = omdb_get(&query).await?;
    Ok(found.search.iter().map(omdb_result).collect())
}

/// An OMDb title as a match: its IMDb id, year, release date and poster, when it has one.
fn omdb_result(found: &OmdbTitle) -> RemoteSearchResult {
    RemoteSearchResult {
        name: found.title.clone(),
        provider_ids: found.imdb_id.iter().map(|i| ("Imdb".to_owned(), i.clone())).collect(),
        production_year: found.year.as_deref().and_then(|y| y.get(..4)?.parse().ok()),
        premiere_date: found.released.as_deref().and_then(released),
        image_url: found.poster.clone().filter(|p| !p.is_empty() && p != "N/A"),
        ..Default::default()
    }
}
