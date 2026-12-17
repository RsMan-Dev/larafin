//! Adds fanart.tv's logos, backgrounds, banners, thumbnails, discs and posters to movies, series, seasons, artists and albums.

use std::cmp::Reverse;
use std::collections::HashMap;

use larafin_sdk::{Extension, RemoteImage, Request, encode, host};
use serde::Deserialize;
use serde_json::{Map, Value};

const API: &str = "https://webservice.fanart.tv/v3.2";
const TTL: u32 = 7 * 24 * 3600;
const MISS: u32 = 3 * 24 * 3600;
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";
const PER_TYPE: usize = 3;
/// fanart.tv documents no limit: a modest pace of our own, 10 calls a second, each waiting its turn rather than meet a 429.
const RATE: (u32, u32) = (10, 1);

/// fanart.tv's image lists by item kind, as (list name, larafin image type).
const MOVIE: &[(&str, &str)] = &[
    ("hdmovielogo", "Logo"),
    ("movielogo", "Logo"),
    ("moviebackground", "Backdrop"),
    ("moviebanner", "Banner"),
    ("moviethumb", "Thumb"),
    ("moviedisc", "Disc"),
    ("hdmovieclearart", "Art"),
    ("movieart", "Art"),
    ("movieposter", "Primary"),
];
const SERIES: &[(&str, &str)] = &[
    ("hdtvlogo", "Logo"),
    ("clearlogo", "Logo"),
    ("showbackground", "Backdrop"),
    ("tvbanner", "Banner"),
    ("tvthumb", "Thumb"),
    ("hdclearart", "Art"),
    ("clearart", "Art"),
    ("tvposter", "Primary"),
];
const SEASON: &[(&str, &str)] = &[("seasonposter", "Primary"), ("seasonthumb", "Thumb"), ("seasonbanner", "Banner")];
const ARTIST: &[(&str, &str)] = &[("artistbackground", "Backdrop"), ("hdmusiclogo", "Logo"), ("musicbanner", "Banner"), ("artistthumb", "Primary")];
const ALBUM: &[(&str, &str)] = &[("albumcover", "Primary"), ("cdart", "Disc")];

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    api_key: String,
    client_key: String,
    language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { api_key: String::new(), client_key: String::new(), language: "en".into() }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    #[serde(rename = "Type")]
    kind: String,
    series_id: Option<String>,
    index_number: Option<u32>,
    #[serde(default)]
    provider_ids: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Entry {
    url: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    likes: Value,
    season: Option<String>,
}

/// Where an item's images are, in the cache under `key`, and the image lists it takes.
struct Target {
    key: String,
    path: String,
    table: &'static [(&'static str, &'static str)],
    season: Option<u32>,
    /// For an album: its MusicBrainz release ids, to find it in the artist's answer.
    albums: Option<Vec<String>>,
}

fn provider(ids: &HashMap<String, String>, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| ids.get(*name)).cloned()
}

fn target(item: &Item) -> Result<Option<Target>, String> {
    if item.kind == "MusicAlbum" {
        // as the plugin: the album is in its artist's answer, found by release group
        let Some(artist) = provider(&item.provider_ids, &["MusicBrainzAlbumArtist"]) else { return Ok(None) };
        let releases = ["MusicBrainzAlbum", "MusicBrainzReleaseGroup"].iter().filter_map(|name| item.provider_ids.get(*name).cloned()).collect();
        return Ok(Some(Target { key: format!("fanart:artist:{artist}"), path: format!("/music/{}", encode(&artist)), table: ALBUM, season: None, albums: Some(releases) }));
    }
    let (kind, path, id, table, season) = match item.kind.as_str() {
        "Movie" => ("movie", "movies", provider(&item.provider_ids, &["Tmdb", "Imdb"]), MOVIE, None),
        "Series" => ("tv", "tv", provider(&item.provider_ids, &["Tvdb"]), SERIES, None),
        "Season" => {
            let (Some(series), Some(number)) = (item.series_id.as_deref(), item.index_number) else { return Ok(None) };
            let show = host::api(&Request::get(&format!("/Items/{series}")))?.parse::<Item>()?;
            ("tv", "tv", provider(&show.provider_ids, &["Tvdb"]), SEASON, Some(number))
        }
        "MusicArtist" => ("artist", "music", provider(&item.provider_ids, &["MusicBrainzArtist"]), ARTIST, None),
        _ => return Ok(None),
    };
    Ok(id.map(|id| Target { key: format!("fanart:{kind}:{id}"), path: format!("/{path}/{}", encode(&id)), table, season, albums: None }))
}

/// The album of an artist's answer whose release group is one of `releases`, as its own answer (its lists).
fn album(body: &[u8], releases: &[String]) -> Vec<u8> {
    let artist: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let found = artist["albums"].as_array().and_then(|albums| {
        albums.iter().find(|album| album["release_group_id"].as_str().is_some_and(|id| releases.iter().any(|release| release.eq_ignore_ascii_case(id))))
    });
    found.map_or_else(Vec::new, |album| serde_json::to_vec(album).unwrap_or_default())
}

/// The answer under the target's key when it is cached, else a new one, kept a week; an absence (empty) three days.
fn cached(target: &Target, settings: &Settings) -> Result<Vec<u8>, String> {
    if let Some(body) = host::cache_get(&target.key) {
        return Ok(body.into_bytes());
    }
    let body = fetch(settings, &target.path)?;
    if let Ok(text) = std::str::from_utf8(&body) {
        host::cache_put(&target.key, text, if body.is_empty() { MISS } else { TTL });
    }
    Ok(body)
}

/// fanart.tv's answer; an empty body when it knows nothing about the item (404).
fn fetch(settings: &Settings, path: &str) -> Result<Vec<u8>, String> {
    let mut request = Request::get(&format!("{API}{path}")).with_header("api-key", &settings.api_key).with_header("User-Agent", AGENT);
    if !settings.client_key.is_empty() {
        request = request.with_header("client-key", &settings.client_key);
    }
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err("fanart.tv busy: no turn within 20 s".into());
    }
    let response = host::fetch(&request)?;
    match response.status {
        404 => Ok(Vec::new()),
        429 => Err("fanart.tv rate limit".into()),
        200..=299 => Ok(response.body),
        status => Err(format!("HTTP {status}")),
    }
}

/// The images of the lists in `table` that fanart.tv has, the preferred language first, then those
/// without a language, then the most liked; at most three per type. A season keeps its own images only.
fn pick(body: &[u8], table: &[(&str, &str)], language: &str, season: Option<u32>) -> Vec<RemoteImage> {
    let lists: Map<String, Value> = serde_json::from_slice(body).unwrap_or_default();
    let mut images = Vec::new();
    for (list, kind) in table {
        let mut entries: Vec<Entry> = lists.get(*list).and_then(|value| serde_json::from_value(value.clone()).ok()).unwrap_or_default();
        entries.retain(|entry| season.is_none_or(|number| entry.season.as_deref() == Some(number.to_string().as_str())));
        entries.sort_by_key(|entry| (rank(&entry.lang, language), Reverse(likes(&entry.likes))));
        images.extend(entries.into_iter().take(PER_TYPE).map(|entry| {
            let lang = (!entry.lang.is_empty() && entry.lang != "00").then_some(entry.lang);
            RemoteImage { kind: kind.to_string(), url: entry.url, language: lang, width: None, height: None }
        }));
    }
    images
}

fn rank(lang: &str, language: &str) -> u8 {
    if lang.eq_ignore_ascii_case(language) {
        0
    } else if lang.is_empty() || lang == "00" {
        1
    } else {
        2
    }
}

/// fanart.tv sends its counts as text.
fn likes(value: &Value) -> u64 {
    value.as_str().and_then(|text| text.parse().ok()).or_else(|| value.as_u64()).unwrap_or(0)
}

pub struct Fanart;

impl Extension for Fanart {
    fn item_images(item: String) -> Result<Vec<RemoteImage>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        let item: Item = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        if settings.api_key.is_empty() {
            return Ok(Vec::new());
        }
        let Some(target) = target(&item)? else { return Ok(Vec::new()) };
        let body = cached(&target, &settings)?;
        let body = match &target.albums {
            Some(releases) => album(&body, releases),
            None => body,
        };
        Ok(pick(&body, target.table, &settings.language, target.season))
    }
}

larafin_sdk::export!(Fanart);

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{"name":"Show","hdtvlogo":[{"url":"l1","lang":"fr","likes":"9"},{"url":"l2","lang":"en","likes":"1"},
        {"url":"l3","lang":"00","likes":"50"},{"url":"l4","lang":"en","likes":"4"},{"url":"l5","lang":"de","likes":"70"}],
        "tvposter":[{"url":"p1","lang":"en","likes":"2"}],
        "seasonposter":[{"url":"s1","lang":"en","likes":"3","season":"1"},{"url":"s2","lang":"en","likes":"8","season":"2"}],
        "seasonthumb":[{"url":"t1","lang":"","likes":"0","season":"all"}]}"#;

    fn urls(images: &[RemoteImage]) -> Vec<(&str, &str)> {
        images.iter().map(|image| (image.kind.as_str(), image.url.as_str())).collect()
    }

    #[test]
    fn lists_map_to_image_types() {
        let images = pick(BODY.as_bytes(), SERIES, "en", None);
        assert_eq!(urls(&images), vec![("Logo", "l4"), ("Logo", "l2"), ("Logo", "l3"), ("Primary", "p1")]);
    }

    #[test]
    fn preferred_language_then_unknown_then_likes() {
        let images = pick(BODY.as_bytes(), SERIES, "en", None);
        let logos: Vec<&str> = images.iter().filter(|image| image.kind == "Logo").map(|image| image.url.as_str()).collect();
        assert_eq!(logos, ["l4", "l2", "l3"]);
        assert_eq!(images[2].language, None);
        assert_eq!(pick(BODY.as_bytes(), SERIES, "fr", None)[0].url, "l1");
    }

    #[test]
    fn season_keeps_its_own_images() {
        assert_eq!(urls(&pick(BODY.as_bytes(), SEASON, "en", Some(2))), vec![("Primary", "s2")]);
        assert_eq!(urls(&pick(BODY.as_bytes(), SEASON, "en", Some(1))), vec![("Primary", "s1")]);
        assert!(pick(BODY.as_bytes(), SEASON, "en", Some(7)).is_empty());
    }

    #[test]
    fn movie_logo_and_art_map_to_types() {
        let body = br#"{"name":"The Matrix","movielogo":[{"url":"m1","lang":"en","likes":"2"}],"movieart":[{"url":"a1","lang":"en","likes":"1"}]}"#;
        assert_eq!(urls(&pick(body, MOVIE, "en", None)), vec![("Logo", "m1"), ("Art", "a1")]);
    }

    #[test]
    fn album_takes_its_own_release_group_from_the_artist() {
        const ANSWER: &str = r#"{"name":"Artist","mbid_id":"a1","albums":[
            {"release_group_id":"rg1","albumcover":[{"url":"c1","likes":"1"}],"cdart":[{"url":"d1","likes":"2"}]},
            {"release_group_id":"rg2","albumcover":[{"url":"c2","likes":"5"}],"cdart":[]}]}"#;
        let second = pick(&album(ANSWER.as_bytes(), &["rg2".into()]), ALBUM, "en", None);
        assert_eq!(urls(&second), vec![("Primary", "c2")]);
        let first = pick(&album(ANSWER.as_bytes(), &["x".into(), "RG1".into()]), ALBUM, "en", None);
        assert_eq!(urls(&first), vec![("Primary", "c1"), ("Disc", "d1")]);
        assert!(album(ANSWER.as_bytes(), &["rg3".into()]).is_empty());
    }

    #[test]
    fn album_without_artist_is_not_looked_up() {
        let no_artist: Item = serde_json::from_str(r#"{"Type":"MusicAlbum","ProviderIds":{"MusicBrainzReleaseGroup":"rg1"}}"#).unwrap();
        assert!(target(&no_artist).unwrap().is_none());
        let with_artist: Item = serde_json::from_str(r#"{"Type":"MusicAlbum","ProviderIds":{"MusicBrainzAlbumArtist":"a1","MusicBrainzReleaseGroup":"rg1"}}"#).unwrap();
        assert_eq!(target(&with_artist).unwrap().map(|t| t.path), Some("/music/a1".into()));
    }

    #[test]
    fn empty_or_unknown_answers_give_nothing() {
        assert!(pick(b"", SERIES, "en", None).is_empty());
        assert!(pick(br#"{"name":"x"}"#, MOVIE, "en", None).is_empty());
    }
}
