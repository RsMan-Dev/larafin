//! TheAudioDB's artists, albums and pictures.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde::de::IgnoredAny;

use super::{Found, first, get, strip_html};

/// The key Jellyfin ships for TheAudioDB (`AudioDbArtistProvider.ApiKey`).
pub(crate) const AUDIODB: &str = "https://www.theaudiodb.com/api/v1/json/195003";

/// The TheAudioDB picture fields of an artist and of an album, with the image type each one is.
pub(crate) const ARTIST_PICTURES: &[(&str, &str)] = &[("Primary", "strArtistThumb"), ("Logo", "strArtistLogo"), ("Banner", "strArtistBanner"), ("Backdrop", "strArtistFanart"), ("Backdrop", "strArtistFanart2"), ("Backdrop", "strArtistFanart3")];

pub(crate) const ALBUM_PICTURES: &[(&str, &str)] = &[("Primary", "strAlbumThumb"), ("Disc", "strAlbumCDart")];

/// A TheAudioDB record: every field is text or null, read by name.
#[derive(Deserialize, schemars::JsonSchema)]
pub struct Record(HashMap<String, Field>);

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
enum Field {
    Text(String),
    #[schemars(skip)]
    Other(IgnoredAny),
}

impl Record {
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.0.get(key) {
            Some(Field::Text(t)) if !t.trim().is_empty() => Some(t.trim()),
            _ => None,
        }
    }

    /// Jellyfin's `GetBiography`: the text in the metadata language, else the English one, else the untagged one.
    pub(crate) fn localized(&self, field: &str, language: &str) -> Option<String> {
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

/// The TheAudioDB pictures of a music artist (by its MusicBrainz id) or album (by its release group), as (type, url).
pub async fn images(kind: &str, ids: &BTreeMap<String, String>) -> laravel::Result<Vec<(&'static str, String)>> {
    let (key, path, pictures) = match kind {
        "MusicArtist" => ("MusicBrainzArtist", "artist-mb.php", ARTIST_PICTURES),
        "MusicAlbum" => ("MusicBrainzReleaseGroup", "album-mb.php", ALBUM_PICTURES),
        _ => return Ok(vec![]),
    };
    let Some(id) = ids.get(key) else { return Ok(vec![]) };
    let Some(found) = first(&format!("{AUDIODB}/{path}"), &[("i", id.as_str())]).await? else { return Ok(vec![]) };
    Ok(pictures.iter().filter_map(|&(kind, field)| Some((kind, found.text(field)?.to_owned()))).collect())
}

/// The TheAudioDB artists of a music artist: by its id, else by its MusicBrainz id, else by name.
pub async fn search_audiodb_artist(ids: &BTreeMap<String, String>, name: &str) -> laravel::Result<Vec<Record>> {
    let (path, query): (&str, Vec<(&str, &str)>) = match (ids.get("AudioDbArtist"), ids.get("MusicBrainzArtist")) {
        (Some(id), _) => ("artist.php", vec![("i", id.as_str())]),
        (None, Some(mbid)) => ("artist-mb.php", vec![("i", mbid.as_str())]),
        _ if name.is_empty() => return Ok(vec![]),
        _ => ("search.php", vec![("s", name)]),
    };
    Ok(get::<Found>(&format!("{AUDIODB}/{path}"), &query).await?.artists.unwrap_or_default())
}

