//! TheAudioDB and MusicBrainz for music artists and albums, as Jellyfin's built-in plugins fill them on a refresh.

use std::collections::{BTreeMap, HashMap};

use laravel::db;
use laravel::http::client;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use super::edit::{add_image, sync_genres};
use super::images::store_bytes;
use super::providers::enabled;
use crate::models::{Item, Library};

/// The key Jellyfin ships for TheAudioDB (`AudioDbArtistProvider.ApiKey`).
const AUDIODB: &str = "https://www.theaudiodb.com/api/v1/json/195003";
const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";

/// A TheAudioDB record: every field is text or null, read by name.
#[derive(Deserialize)]
struct Record(HashMap<String, Field>);

#[derive(Deserialize)]
#[serde(untagged)]
enum Field {
    Text(String),
    Other(IgnoredAny),
}

impl Record {
    fn text(&self, key: &str) -> Option<&str> {
        match self.0.get(key) {
            Some(Field::Text(t)) if !t.trim().is_empty() => Some(t.trim()),
            _ => None,
        }
    }

    /// Jellyfin's `GetBiography`: the text in the metadata language, else the English one, else the untagged one.
    fn localized(&self, field: &str, language: &str) -> Option<String> {
        let suffix = match language.split(['-', '_']).next().unwrap_or_default() {
            "he" => "IL".to_owned(),
            "ja" => "JP".to_owned(),
            "no" | "nb" | "nn" => "NO".to_owned(),
            "sv" => "SE".to_owned(),
            "zh" => "CN".to_owned(),
            l @ ("de" | "en" | "es" | "fr" | "hu" | "it" | "nl" | "pl" | "pt" | "ru") => l.to_uppercase(),
            _ => "EN".to_owned(),
        };
        let text = self.text(&format!("{field}{suffix}")).or(self.text(&format!("{field}EN"))).or(self.text(field))?;
        Some(strip_html(text))
    }
}

#[derive(Deserialize)]
struct Found {
    #[serde(alias = "album", alias = "release-groups")]
    artists: Option<Vec<Record>>,
}

fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

async fn get<T: DeserializeOwned>(url: &str, query: &[(&str, &str)]) -> laravel::Result<T> {
    let agent = concat!("Larafin/", env!("CARGO_PKG_VERSION"));
    let response = client::get(url).query(query).user_agent(agent).accept_json().await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    response.json::<T>().map_err(|_| laravel::abort(502))
}

/// The first record of a TheAudioDB or MusicBrainz list answer.
async fn first(url: &str, query: &[(&str, &str)]) -> laravel::Result<Option<Record>> {
    Ok(get::<Found>(url, query).await?.artists.and_then(|list| list.into_iter().next()))
}

/// Fills a music artist or album from MusicBrainz (its id, found by name) and TheAudioDB (text and images),
/// for the providers its library turns on. `replace` overwrites what the item already has.
pub async fn refresh(mut item: Item, language: &str, replace: bool, replace_images: bool) -> laravel::Result<()> {
    let artist = match item.kind.as_str() {
        "MusicArtist" => true,
        "MusicAlbum" => false,
        _ => return Ok(()),
    };
    let library = match item.library_id {
        Some(id) => Library::find(id).await?,
        None => None,
    };
    let options = library.as_ref().and_then(|l| l.options.as_ref());
    let mut ids: BTreeMap<String, String> = item.provider_ids.as_deref().cloned().unwrap_or_default();
    let (mbid_key, search, query) = if artist {
        ("MusicBrainzArtist", "artist", format!("\"{}\"", item.name))
    } else {
        let by = item.artists.as_deref().and_then(|a| a.first()).map(|a| format!(" AND artist:\"{a}\"")).unwrap_or_default();
        ("MusicBrainzReleaseGroup", "release-group", format!("releasegroup:\"{}\"{by}", item.name))
    };
    if !ids.contains_key(mbid_key) && enabled(options, &item.kind, "MusicBrainz") {
        musicbrainz_turn().await;
        let url = format!("{MUSICBRAINZ}/{search}/");
        if let Some(id) = first(&url, &[("query", &query), ("fmt", "json"), ("limit", "1")]).await?.and_then(|r| r.text("id").map(str::to_owned)) {
            ids.insert(mbid_key.to_owned(), id);
        }
    }
    let url = match (ids.get(mbid_key), ids.get("AudioDbArtist")) {
        (Some(mbid), _) if artist => format!("{AUDIODB}/artist-mb.php?i={mbid}"),
        (None, Some(id)) if artist => format!("{AUDIODB}/artist.php?i={id}"),
        (Some(mbid), _) => format!("{AUDIODB}/album-mb.php?i={mbid}"),
        _ => String::new(),
    };
    let found = match url.is_empty() || !enabled(options, &item.kind, "TheAudioDB") {
        true => None,
        false => first(&url, &[]).await?,
    };
    let Some(found) = found else {
        item.update().provider_ids(Some(db::Json(ids))).await?;
        return Ok(());
    };
    let (prefix, year, images): (&str, &str, &[(&str, &str)]) = if artist {
        ("strBiography", "intFormedYear", &[("Primary", "strArtistThumb"), ("Logo", "strArtistLogo"), ("Banner", "strArtistBanner"), ("Backdrop", "strArtistFanart"), ("Backdrop", "strArtistFanart2"), ("Backdrop", "strArtistFanart3")])
    } else {
        ("strDescription", "intYearReleased", &[("Primary", "strAlbumThumb"), ("Disc", "strAlbumCDart")])
    };
    for (key, field) in [("AudioDbArtist", "idArtist"), ("AudioDbAlbum", "idAlbum"), ("MusicBrainzArtist", "strMusicBrainzID"), ("MusicBrainzAlbumArtist", "strMusicBrainzArtistID")] {
        // An album's strMusicBrainzID is its release group, already the key it was found by.
        if let Some(v) = found.text(field).filter(|_| artist || field != "strMusicBrainzID") {
            ids.insert(key.to_owned(), v.to_owned());
        }
    }
    let overview = found.localized(prefix, language).filter(|_| replace || item.overview.is_none()).or(item.overview.clone());
    let year = found.text(year).and_then(|y| y.parse().ok()).filter(|_| replace || item.year.is_none()).or(item.year);
    item.update().provider_ids(Some(db::Json(ids))).overview(overview).year(year).await?;
    let genres: Vec<String> = ["strGenre", "strSubGenre"].iter().filter_map(|g| found.text(g)).map(str::to_owned).collect();
    if !genres.is_empty() && (replace || item.genres().get().await?.is_empty()) {
        sync_genres(&item, &genres).await?;
    }
    let had: Vec<String> = item.images.as_deref().into_iter().flatten().map(|i| i.kind.clone()).collect();
    if replace_images && images.iter().any(|(k, f)| *k == "Backdrop" && found.text(f).is_some()) {
        let kept: Vec<_> = item.images.as_deref().into_iter().flatten().filter(|i| i.kind != "Backdrop").cloned().collect();
        item.update().images(Some(db::Json(kept))).await?;
    }
    for (kind, field) in images {
        let Some(url) = found.text(field).filter(|_| replace_images || !had.iter().any(|h| h == kind)) else { continue };
        // A picture that cannot be fetched leaves the item as it was; the log says why.
        match download(url, kind, &item.id.simple().to_string()).await {
            Ok(entry) => add_image(&mut item, entry).await?,
            Err(e) => tracing::warn!(url, error = ?e, "TheAudioDB image skipped"),
        }
    }
    Ok(())
}

/// MusicBrainz allows one request a second per client: a library refresh waits its turn.
async fn musicbrainz_turn() {
    static LAST: tokio::sync::Mutex<Option<tokio::time::Instant>> = tokio::sync::Mutex::const_new(None);
    let mut last = LAST.lock().await;
    if let Some(at) = *last {
        tokio::time::sleep_until(at + std::time::Duration::from_secs(1)).await;
    }
    *last = Some(tokio::time::Instant::now());
}

async fn download(url: &str, kind: &str, name: &str) -> laravel::Result<crate::models::Image> {
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    store_bytes(response.bytes().to_vec(), kind, name).await
}
