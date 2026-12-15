//! Remote search and apply for the items a library identifies online: TheMovieDb, The Open Movie Database,
//! MusicBrainz and TheAudioDB, merged as Jellyfin's ProviderManager does.

use laravel::validation::Valid;
use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::http::{client, NoContent};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::jellyfin::api::providers::enabled;
use crate::jellyfin::api::{metadata, music_providers};
use crate::jellyfin::defaults;
use crate::jellyfin::resources::parse_id;
use crate::models::{Item, LazyJson, Library, User};
use crate::policies::AdminPolicy;

const TMDB: &str = "TheMovieDb";
const OMDB: &str = "The Open Movie Database";
const OMDB_URL: &str = "https://www.omdbapi.com";
const OMDB_KEY: &str = "2c9d9507";
const KINDS: [&str; 9] = ["Movie", "Series", "Trailer", "BoxSet", "Person", "MusicAlbum", "MusicArtist", "MusicVideo", "Book"];

/// A match as the remote search lists it, and as the apply takes it back.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct RemoteSearchResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default)]
    provider_ids: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    production_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index_number_end: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_index_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_url: Option<String>,
    #[serde(default)]
    search_provider_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    overview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_artist: Option<Box<RemoteSearchResult>>,
    #[serde(default)]
    artists: Vec<RemoteSearchResult>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
pub struct SearchInfo {
    name: Option<String>,
    year: Option<i32>,
    provider_ids: BTreeMap<String, String>,
    metadata_language: Option<String>,
    album_artists: Vec<RemoteSearchResult>,
}

/// The search a scan or a refresh sends for an item: its name, year and ids.
pub(crate) fn search_info(name: Option<String>, year: Option<i32>, provider_ids: BTreeMap<String, String>) -> SearchInfo {
    SearchInfo { name, year, provider_ids, ..Default::default() }
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
#[validate(anyone)]
pub struct RemoteSearchQuery {
    search_info: SearchInfo,
    item_id: Option<String>,
    search_provider_name: Option<String>,
    include_disabled_providers: bool,
}

impl RemoteSearchResult {
    pub(crate) fn provider_ids(&self) -> &BTreeMap<String, String> {
        &self.provider_ids
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOptions {
    #[serde(default = "defaults::yes")]
    replace_all_images: bool,
}

/// The Jellyfin name of a kind the search knows, whatever its case or underscores.
fn kind_name(kind: &str) -> Option<&'static str> {
    let kind = kind.replace('_', "");
    KINDS.into_iter().find(|k| k.eq_ignore_ascii_case(&kind))
}

/// The providers a kind searches, in Jellyfin's order.
fn providers(kind: &str) -> &'static [&'static str] {
    match kind {
        "Movie" | "Series" => &[TMDB, OMDB],
        "Trailer" => &[OMDB],
        "BoxSet" | "Person" => &[TMDB],
        "MusicArtist" => &["MusicBrainz", "TheAudioDB"],
        "MusicAlbum" => &["MusicBrainz"],
        _ => &[],
    }
}

/// The value under a provider id key, whatever the key's case.
fn id<'a>(ids: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    ids.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

/// The TMDB id, only when it is digits: it goes into a request path.
fn tmdb_id(ids: &BTreeMap<String, String>) -> Option<&str> {
    id(ids, "Tmdb").filter(|i| i.bytes().all(|b| b.is_ascii_digit()))
}

/// The options of the library an item belongs to; `None` when the id names no library item.
async fn library_options(id: Option<&str>) -> laravel::Result<Option<Option<Value>>> {
    let Some(item) = id.and_then(parse_id) else { return Ok(None) };
    let Some(item) = Item::find(item).await? else { return Ok(None) };
    let Some(library) = item.library_id else { return Ok(None) };
    Ok(Some(Library::find(library).await?.and_then(|l| l.options)))
}

/// `POST /Items/RemoteSearch/{kind}`: the matches of each provider the kind has, merged.
pub async fn search(Authenticated(user): Authenticated<User>, Params(kind): Params<String>, tmdb: Section<Tmdb>, server: Section<Server>, Valid(query): Valid<RemoteSearchQuery>) -> laravel::Result<Json<Vec<RemoteSearchResult>>> {
    let kind = kind_name(&kind).or_abort(404)?;
    if matches!(kind, "MusicVideo" | "Book") {
        return Ok(Json(vec![]));
    }
    // As Jellyfin's ItemLookupController, only the person search needs an administrator.
    if kind == "Person" {
        user.authorize(AdminPolicy::manage, ()).await?;
    }
    let info = query.search_info;
    let language = match info.metadata_language.clone().filter(|l| !l.is_empty()) {
        Some(language) => language,
        None => metadata::language(&server).await?,
    };
    let options = if query.include_disabled_providers { None } else { library_options(query.item_id.as_deref()).await? };
    let wanted = query.search_provider_name.as_deref().filter(|p| !p.is_empty());
    let mut found: Vec<RemoteSearchResult> = vec![];
    for name in providers(kind).iter().copied() {
        if wanted.is_some_and(|w| !w.eq_ignore_ascii_case(name)) || (name == TMDB && tmdb.key.is_none()) {
            continue;
        }
        if let Some(options) = &options
            && !enabled(options.as_ref(), kind, name) {
                continue;
            }
        let list = match name {
            TMDB => tmdb_search(kind, &tmdb, &info, &language).await,
            OMDB => omdb_search(kind, &info).await,
            "MusicBrainz" if kind == "MusicAlbum" => musicbrainz_albums(&info).await,
            "MusicBrainz" => musicbrainz_artists(&info).await,
            _ => audiodb_artists(&info).await,
        };
        match list {
            Ok(mut list) => {
                list.iter_mut().for_each(|r| r.search_provider_name = name.to_owned());
                merge(&mut found, list);
            }
            Err(e) => tracing::warn!(provider = name, error = ?e, "remote search provider skipped"),
        }
    }
    Ok(Json(found))
}

/// A match another provider found for the same item joins the first one that shares an id; else it is added.
fn merge(found: &mut Vec<RemoteSearchResult>, list: Vec<RemoteSearchResult>) {
    for r in list {
        let same = found.iter().position(|f| f.provider_ids.iter().any(|(k, v)| r.provider_ids.get(k).is_some_and(|w| w.eq_ignore_ascii_case(v))));
        match same {
            Some(i) => {
                let f = &mut found[i];
                for (k, v) in r.provider_ids {
                    f.provider_ids.entry(k).or_insert(v);
                }
                if f.image_url.is_none() {
                    f.image_url = r.image_url;
                }
            }
            None => found.push(r),
        }
    }
}

/// TheMovieDb matches: by its TMDB id, else by its IMDb or TVDB id (movies and series), else by name.
pub(crate) async fn tmdb_search(kind: &str, tmdb: &Tmdb, info: &SearchInfo, language: &str) -> laravel::Result<Vec<RemoteSearchResult>> {
    let Some(path) = metadata::path(kind) else { return Ok(vec![]) };
    if let Some(id) = tmdb_id(&info.provider_ids) {
        let query = [("language", language.to_owned()), ("append_to_response", "external_ids".into())];
        let found = metadata::fetch(tmdb, &format!("{path}/{id}"), &query).await?;
        return Ok(vec![tmdb_result(&found, kind)]);
    }
    if matches!(kind, "Movie" | "Series") {
        let list = if kind == "Movie" { "movie_results" } else { "tv_results" };
        for (key, source) in [("Imdb", "imdb_id"), ("Tvdb", "tvdb_id")] {
            let Some(ext) = id(&info.provider_ids, key).filter(|e| e.bytes().all(|b| b.is_ascii_alphanumeric())) else { continue };
            let query = [("external_source", source.to_owned()), ("language", language.to_owned())];
            let found = metadata::fetch(tmdb, &format!("find/{ext}"), &query).await?;
            return Ok(found[list].as_array().into_iter().flatten().map(|v| {
                let mut r = tmdb_result(v, kind);
                if key == "Imdb" {
                    r.provider_ids.insert("Imdb".into(), ext.into());
                }
                r
            }).collect());
        }
    }
    let Some(name) = info.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { return Ok(vec![]) };
    let mut query = vec![("query", name.to_owned()), ("language", language.to_owned())];
    if let (Some(year), "Movie") = (info.year, kind) {
        query.push(("year", year.to_string()));
    }
    let found = metadata::fetch(tmdb, &format!("search/{path}"), &query).await?;
    Ok(found["results"].as_array().into_iter().flatten().map(|v| tmdb_result(v, kind)).collect())
}

/// A TMDB movie, series, collection or person as a match; the ids it has are kept, the images are the original ones.
fn tmdb_result(found: &Value, kind: &str) -> RemoteSearchResult {
    let date = found.get("release_date").or(found.get("first_air_date")).unwrap_or(&Value::Null);
    let picture = found.get("poster_path").or(found.get("profile_path")).unwrap_or(&Value::Null);
    let mut provider_ids = BTreeMap::from([("Tmdb".to_owned(), found["id"].to_string())]);
    if let Some(imdb) = found["imdb_id"].as_str().or(found["external_ids"]["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        provider_ids.insert("Imdb".into(), imdb.into());
    }
    if let (true, Some(tvdb)) = (kind == "Series", found["external_ids"]["tvdb_id"].as_i64()) {
        provider_ids.insert("Tvdb".into(), tvdb.to_string());
    }
    RemoteSearchResult {
        name: found.get("title").or(found.get("name")).or(found.get("original_title")).or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned),
        provider_ids,
        production_year: metadata::year(date),
        premiere_date: date.as_str().and_then(premiere),
        image_url: metadata::image(picture, "original"),
        overview: if kind == "BoxSet" { None } else { found["overview"].as_str().or(found["biography"].as_str()).map(str::to_owned) },
        ..Default::default()
    }
}

/// A TMDB or MusicBrainz date ("1979", "1979-05", "1979-05-25") as the UTC premiere date Jellyfin shows.
fn premiere(date: &str) -> Option<String> {
    let mut parts = date.split('-');
    let year = parts.next().filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))?;
    let month = parts.next().unwrap_or("01");
    let day = parts.next().unwrap_or("01");
    Some(format!("{year}-{month:0>2}-{day:0>2}T00:00:00.0000000Z"))
}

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
async fn omdb_search(kind: &str, info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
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

/// MusicBrainz artists as matches, with the year of the artist's life span.
async fn musicbrainz_artists(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = music_providers::search_musicbrainz_artist(id(&info.provider_ids, "MusicBrainzArtist"), name).await?;
    Ok(found.iter().map(|a| {
        let begin = &a["life-span"]["begin"];
        RemoteSearchResult {
            name: a["name"].as_str().map(str::to_owned),
            provider_ids: a["id"].as_str().map(|i| ("MusicBrainzArtist".to_owned(), i.to_owned())).into_iter().collect(),
            production_year: metadata::year(begin),
            premiere_date: begin.as_str().and_then(premiere),
            ..Default::default()
        }
    }).collect())
}

/// MusicBrainz releases as matches, with their artist credits: the first one is the album artist.
async fn musicbrainz_albums(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let album_artist = info.album_artists.first().and_then(|a| a.name.as_deref()).unwrap_or_default();
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = music_providers::search_musicbrainz_album(&info.provider_ids, name, album_artist).await?;
    Ok(found.iter().map(musicbrainz_album).collect())
}

fn musicbrainz_album(release: &Value) -> RemoteSearchResult {
    let artists: Vec<RemoteSearchResult> = release["artist-credit"].as_array().into_iter().flatten().map(|c| RemoteSearchResult {
        name: c["name"].as_str().map(str::to_owned),
        provider_ids: c["artist"]["id"].as_str().map(|i| ("MusicBrainzArtist".to_owned(), i.to_owned())).into_iter().collect(),
        ..Default::default()
    }).collect();
    let date = &release["date"];
    RemoteSearchResult {
        name: release["title"].as_str().map(str::to_owned),
        provider_ids: [("MusicBrainzAlbum", &release["id"]), ("MusicBrainzReleaseGroup", &release["release-group"]["id"])]
            .into_iter().filter_map(|(k, v)| Some((k.to_owned(), v.as_str()?.to_owned()))).collect(),
        production_year: metadata::year(date),
        premiere_date: date.as_str().and_then(premiere),
        album_artist: artists.first().map(|a| Box::new(a.clone())),
        artists,
        search_provider_name: String::new(),
        ..Default::default()
    }
}

/// TheAudioDB artists as matches: their text, thumbnail, English biography and founding year.
async fn audiodb_artists(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = music_providers::search_audiodb_artist(&info.provider_ids, name).await?;
    Ok(found.iter().map(|a| RemoteSearchResult {
        name: a.text("strArtist").map(str::to_owned),
        provider_ids: [("AudioDbArtist", "idArtist"), ("MusicBrainzArtist", "strMusicBrainzID")].into_iter().filter_map(|(k, f)| Some((k.to_owned(), a.text(f)?.to_owned()))).collect(),
        production_year: a.text("intFormedYear").and_then(|y| y.parse().ok()),
        image_url: a.text("strArtistThumb").map(str::to_owned),
        overview: a.text("strBiographyEN").map(music_providers::strip_html).filter(|o| !o.is_empty()),
        ..Default::default()
    }).collect())
}

/// `POST /Items/RemoteSearch/Apply/{id}`: the chosen match's ids replace the item's, then its metadata is refreshed.
pub async fn apply(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<ApplyOptions>, tmdb: Section<Tmdb>, server: Section<Server>, Valid(chosen): Valid<RemoteSearchResult>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let ids: BTreeMap<String, String> = chosen.provider_ids.into_iter().filter(|(k, v)| !k.is_empty() && !k.contains('=') && !v.trim().is_empty()).map(|(k, v)| (k, v.trim().to_owned())).collect();
    item.update().provider_ids(Some(LazyJson::from(ids.clone()))).await?;
    if item.lock_data {
        return Ok(NoContent);
    }
    let language = metadata::language(&server).await?;
    let replace = options.replace_all_images;
    if matches!(item.kind.as_str(), "MusicArtist" | "MusicAlbum") {
        music_providers::refresh(item, &language, true, replace).await
    } else {
        match metadata::path(&item.kind).filter(|_| tmdb.key.is_some()) {
            Some(path) => match metadata::tmdb_id_of(&tmdb, path, Some(&ids)).await? {
                Some(tmdb_id) => metadata::apply_details(&mut item, &tmdb, path, &tmdb_id, language, replace, false).await,
                None => Ok(()),
            },
            None => Ok(()),
        }
    }?;
    Ok(NoContent)
}
