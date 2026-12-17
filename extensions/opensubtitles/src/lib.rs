//! Finds a movie's or an episode's subtitles on OpenSubtitles.com and downloads one as SRT.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, LogLevel, Request, Response, SubtitleFile, SubtitleInfo, host};
use serde::Deserialize;
use serde_json::{Value, json};

const API: &str = "https://api.opensubtitles.com/api/v1";
const AGENT: &str = "larafin v1.0";
const LIMIT: usize = 30;
const MISS: u32 = 3 * 24 * 3600;
const DAY: u64 = 24 * 3600;
const QUOTA: &str = "quota";
const MAX_WAIT: u64 = 60;
/// OpenSubtitles' documented limit: 40 calls every 10 seconds; each call waits its turn under it.
const RATE: (u32, u32) = (40, 10);

#[derive(Deserialize, Default)]
#[serde(default)]
struct Settings {
    api_key: String,
    username: String,
    password: String,
    machine_translated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    #[serde(rename = "Type")]
    kind: String,
    parent_index_number: Option<u32>,
    index_number: Option<u32>,
    #[serde(default)]
    provider_ids: HashMap<String, String>,
    #[serde(default)]
    series_provider_ids: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Search {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    attributes: Attributes,
}

#[derive(Deserialize)]
struct Attributes {
    release: Option<String>,
    #[serde(default)]
    hearing_impaired: bool,
    #[serde(default)]
    files: Vec<File>,
    download_count: Option<u64>,
    ratings: Option<f64>,
    from_trusted: Option<bool>,
    moviehash_match: Option<bool>,
}

#[derive(Deserialize)]
struct File {
    file_id: u64,
    #[serde(default)]
    file_name: String,
}

#[derive(Deserialize)]
struct Session {
    token: String,
    base_url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Link {
    link: Option<String>,
    message: Option<String>,
    remaining: Option<i64>,
    reset_time_utc: Option<String>,
}

/// The OpenSubtitles code of a Jellyfin language code, in its bibliographic (B) or terminology (T) form.
fn language_code(language: &str) -> Option<&'static str> {
    Some(match language {
        "afr" => "af",
        "ara" => "ar",
        "ben" => "bn",
        "bos" => "bs",
        "bul" => "bg",
        "cat" => "ca",
        "ces" | "cze" => "cs",
        "dan" => "da",
        "deu" | "ger" => "de",
        "ell" | "gre" => "el",
        "eng" => "en",
        "est" => "et",
        "eus" | "baq" => "eu",
        "fas" | "per" => "fa",
        "fin" => "fi",
        "fra" | "fre" => "fr",
        "glg" => "gl",
        "heb" => "he",
        "hin" => "hi",
        "hrv" => "hr",
        "hun" => "hu",
        "ind" => "id",
        "isl" | "ice" => "is",
        "ita" => "it",
        "jpn" => "ja",
        "kor" => "ko",
        "lav" => "lv",
        "lit" => "lt",
        "mkd" | "mac" => "mk",
        "msa" | "may" => "ms",
        "nld" | "dut" => "nl",
        "nob" | "nor" => "no",
        "pob" => "pt-br",
        "pol" => "pl",
        "por" => "pt-pt",
        "ron" | "rum" => "ro",
        "rus" => "ru",
        "slk" | "slo" => "sk",
        "slv" => "sl",
        "spa" => "es",
        "sqi" | "alb" => "sq",
        "srp" => "sr",
        "swe" => "sv",
        "tgl" => "tl",
        "tha" => "th",
        "tur" => "tr",
        "ukr" => "uk",
        "vie" => "vi",
        "zho" | "chi" => "zh-cn",
        _ => return None,
    })
}

fn digits(text: &str) -> Option<&str> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then_some(text)
}

/// The IMDb digits (no `tt`, no leading zeros) when usable, else the TMDB id; `parent` for a show's ids.
fn title_id(ids: &HashMap<String, String>, parent: bool) -> Option<(String, String)> {
    let prefix = if parent { "parent_" } else { "" };
    let imdb = ids.get("Imdb").and_then(|id| digits(id.strip_prefix("tt").unwrap_or(id).trim_start_matches('0')));
    match imdb {
        Some(id) => Some((format!("{prefix}imdb_id"), id.to_owned())),
        None => ids.get("Tmdb").and_then(|id| digits(id)).map(|id| (format!("{prefix}tmdb_id"), id.to_owned())),
    }
}

/// The search query string, its keys sorted; none when the item or the language cannot be searched.
fn search_query(item: &Item, language: &str, machine_translated: bool) -> Option<String> {
    let mut params = BTreeMap::new();
    params.insert("languages".to_owned(), language_code(language)?.to_owned());
    if !machine_translated {
        params.insert("machine_translated".to_owned(), "exclude".to_owned());
        params.insert("ai_translated".to_owned(), "exclude".to_owned());
    }
    match item.kind.as_str() {
        "Movie" => {
            let (key, id) = title_id(&item.provider_ids, false)?;
            params.insert(key, id);
            params.insert("type".to_owned(), "movie".to_owned());
        }
        "Episode" => {
            let (key, id) = title_id(&item.series_provider_ids, true)?;
            params.insert(key, id);
            params.insert("type".to_owned(), "episode".to_owned());
            params.insert("season_number".to_owned(), item.parent_index_number?.to_string());
            params.insert("episode_number".to_owned(), item.index_number?.to_string());
        }
        _ => return None,
    }
    Some(params.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("&"))
}

/// The plugin's order: hash matches, then downloads, ratings and trusted uploaders, best first.
fn rank(attributes: &Attributes) -> (bool, u64, f64, bool) {
    (
        attributes.moviehash_match.unwrap_or(false),
        attributes.download_count.unwrap_or(0),
        attributes.ratings.unwrap_or(0.0),
        attributes.from_trusted.unwrap_or(false),
    )
}

fn subtitles(body: &[u8], language: &str) -> Result<Vec<SubtitleInfo>, String> {
    let mut search: Search = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    search.data.sort_by(|a, b| rank(&b.attributes).partial_cmp(&rank(&a.attributes)).unwrap_or(Ordering::Equal));
    Ok(search
        .data
        .into_iter()
        .filter_map(|entry| {
            let attributes = entry.attributes;
            let file = attributes.files.into_iter().next()?;
            let name = attributes.release.filter(|release| !release.is_empty()).unwrap_or(file.file_name);
            Some(SubtitleInfo {
                id: format!("{}:{language}", file.file_id),
                name,
                language: language.to_owned(),
                format: "srt".to_owned(),
                hearing_impaired: attributes.hearing_impaired,
            })
        })
        .take(LIMIT)
        .collect())
}

/// Sends a request with the headers every OpenSubtitles call carries.
fn send(settings: &Settings, request: Request) -> Result<Response, String> {
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err("OpenSubtitles busy: no turn within 20 s".into());
    }
    host::fetch(&request.with_header("Api-Key", &settings.api_key).with_header("User-Agent", AGENT).with_header("Accept", "application/json"))
}

fn check(response: Response) -> Result<Response, String> {
    if response.status < 400 {
        return Ok(response);
    }
    let message = serde_json::from_slice::<Value>(&response.body)
        .ok()
        .and_then(|value| value["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| String::from_utf8_lossy(&response.body[..response.body.len().min(200)]).into_owned());
    Err(format!("OpenSubtitles answered {}: {message}", response.status))
}

fn stored(key: &str) -> Option<String> {
    host::get(key).and_then(|bytes| String::from_utf8(bytes).ok())
}

/// Signs in with the username and password, keeps the token and the API host, and returns the token.
fn login(settings: &Settings) -> Result<String, String> {
    let body = json!({"username": settings.username, "password": settings.password});
    let answer = check(send(settings, Request::post_json(&format!("{API}/login"), &body))?)?;
    let session: Session = serde_json::from_slice(&answer.body).map_err(|e| e.to_string())?;
    host::set("token", session.token.as_bytes());
    host::set("base_url", session.base_url.as_bytes());
    Ok(session.token)
}

fn download(settings: &Settings, file_id: u64, token: &str) -> Result<Response, String> {
    let base = match stored("base_url") {
        Some(domain) if !domain.is_empty() && domain != "api.opensubtitles.com" => format!("https://{domain}/api/v1"),
        _ => API.to_owned(),
    };
    let request = Request::post_json(&format!("{base}/download"), &json!({"file_id": file_id, "sub_format": "srt"}))
        .with_header("Authorization", &format!("Bearer {token}"));
    send(settings, request)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Seconds since 1970 of a UTC time such as `2026-12-18T12:00:00.000Z`.
fn epoch(iso: &str) -> Option<u64> {
    let (date, time) = iso.split_once('T')?;
    let date = date.split('-').map(|part| part.parse::<i64>()).collect::<Result<Vec<_>, _>>().ok()?;
    let time = time.get(..8)?.split(':').map(|part| part.parse::<i64>()).collect::<Result<Vec<_>, _>>().ok()?;
    let (&[year, month, day], &[hour, minute, second]) = (date.as_slice(), time.as_slice()) else { return None };
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

/// The UTC second the daily quota renews at, when a `/download` answer says it is spent (406, or nothing left).
fn spent_until(status: u16, body: &[u8], now: u64) -> Option<u64> {
    let link: Link = serde_json::from_slice(body).unwrap_or_default();
    if status != 406 && link.remaining != Some(0) {
        return None;
    }
    let until = link.reset_time_utc.as_deref().and_then(epoch).unwrap_or(now + DAY);
    (until > now).then_some(until)
}

/// Why a download must not be sent, found without any call: no account, or the quota spent until `spent`.
fn refusal(settings: &Settings, now: u64, spent: Option<&str>) -> Option<String> {
    if settings.username.is_empty() || settings.password.is_empty() {
        return Some("OpenSubtitles downloads need a username and password: set them in the extension settings".into());
    }
    let until: u64 = spent?.parse().ok()?;
    (until > now).then(|| format!("OpenSubtitles daily download quota spent, downloads paused until {until}"))
}

struct Ext;

impl Extension for Ext {
    fn search_subtitles(item: String, language: String) -> Result<Vec<SubtitleInfo>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        if settings.api_key.is_empty() {
            return Err("no OpenSubtitles API key".into());
        }
        let item: Item = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        let Some(query) = search_query(&item, &language, settings.machine_translated) else {
            return Ok(Vec::new());
        };
        // a search that found nothing is not asked again for three days
        let miss = format!("miss:{query}");
        if host::cache_get(&miss).is_some() {
            return Ok(Vec::new());
        }
        let answer = check(send(&settings, Request::get(&format!("{API}/subtitles?{query}")))?)?;
        let found = subtitles(&answer.body, &language)?;
        if found.is_empty() {
            host::cache_put(&miss, "", MISS);
        }
        Ok(found)
    }

    fn fetch_subtitle(id: String) -> Result<SubtitleFile, String> {
        // the id carries the searched language: the download alone does not tell it
        let (file_id, language) = id.split_once(':').unwrap_or((&id, ""));
        let file_id: u64 = file_id.parse().map_err(|_| format!("no subtitle `{id}`"))?;
        let settings = larafin_sdk::settings::<Settings>()?;
        if settings.api_key.is_empty() {
            return Err("no OpenSubtitles API key".into());
        }
        let now = now();
        if let Some(reason) = refusal(&settings, now, host::cache_get(QUOTA).as_deref()) {
            host::log(LogLevel::Warn, &reason);
            return Err(reason);
        }
        let mut token = match stored("token") {
            Some(token) => token,
            None => login(&settings)?,
        };
        let mut response = download(&settings, file_id, &token)?;
        if response.status == 401 {
            token = login(&settings)?;
            response = download(&settings, file_id, &token)?;
        }
        if response.status == 429 {
            let wait: u64 = response.header("retry-after").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
            // shortcut: Retry-After as seconds only (an HTTP date counts as 1 s), one retry, no wait past a minute
            std::thread::sleep(Duration::from_secs(wait.min(MAX_WAIT)));
            response = download(&settings, file_id, &token)?;
        }
        if let Some(until) = spent_until(response.status, &response.body, now) {
            host::cache_put(QUOTA, &until.to_string(), (until - now) as u32);
            host::log(LogLevel::Warn, &format!("OpenSubtitles daily download quota spent, downloads paused until {until}"));
        }
        let link: Link = serde_json::from_slice(&check(response)?.body).map_err(|e| e.to_string())?;
        let Some(url) = link.link else {
            return Err(link.message.unwrap_or_else(|| "OpenSubtitles gave no link".into()));
        };
        if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
            return Err("OpenSubtitles busy: no turn within 20 s".into());
        }
        let file = check(host::fetch(&Request::get(&url))?)?;
        Ok(SubtitleFile { format: "srt".into(), language: language.to_owned(), data: file.body })
    }
}

larafin_sdk::export!(Ext);

#[cfg(test)]
mod tests {
    use super::*;

    fn item(json: &str) -> Item {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn languages_map_to_opensubtitles_codes() {
        assert_eq!(language_code("fre"), Some("fr"));
        assert_eq!(language_code("fra"), Some("fr"));
        assert_eq!(language_code("pob"), Some("pt-br"));
        assert_eq!(language_code("por"), Some("pt-pt"));
        assert_eq!(language_code("chi"), Some("zh-cn"));
        assert_eq!(language_code("eng"), Some("en"));
        assert_eq!(language_code("xxx"), None);
    }

    #[test]
    fn movie_query_uses_imdb_digits_with_sorted_keys() {
        let movie = item(r#"{"Type":"Movie","ProviderIds":{"Imdb":"tt0133093","Tmdb":"603"}}"#);
        assert_eq!(
            search_query(&movie, "eng", false).as_deref(),
            Some("ai_translated=exclude&imdb_id=133093&languages=en&machine_translated=exclude&type=movie")
        );
        let tmdb = item(r#"{"Type":"Movie","ProviderIds":{"Imdb":"tt","Tmdb":"603"}}"#);
        assert_eq!(search_query(&tmdb, "eng", true).as_deref(), Some("languages=en&tmdb_id=603&type=movie"));
    }

    #[test]
    fn episode_query_uses_the_show_ids_and_numbers() {
        let episode = item(
            r#"{"Type":"Episode","ParentIndexNumber":1,"IndexNumber":2,"ProviderIds":{"Tmdb":"9"},"SeriesProviderIds":{"Imdb":"tt0903747"}}"#,
        );
        assert_eq!(
            search_query(&episode, "fre", true).as_deref(),
            Some("episode_number=2&languages=fr&parent_imdb_id=903747&season_number=1&type=episode")
        );
        let unnumbered = item(r#"{"Type":"Episode","SeriesProviderIds":{"Tmdb":"1396"}}"#);
        assert_eq!(search_query(&unnumbered, "fre", true), None);
    }

    #[test]
    fn best_entry_and_its_first_file_come_first() {
        let body = br#"{"data":[
            {"attributes":{"download_count":2,"from_trusted":true,"files":[{"file_id":1,"file_name":"a.srt"}]}},
            {"attributes":{"download_count":9,"ratings":3.0,"files":[{"file_id":20,"file_name":"b.srt"},{"file_id":21,"file_name":"c.srt"}]}},
            {"attributes":{"download_count":9,"ratings":8.5,"moviehash_match":null,"from_trusted":null,"files":[{"file_id":30,"file_name":"d.srt"}]}}
        ]}"#;
        let found = subtitles(body, "en").unwrap();
        let ids: Vec<&str> = found.iter().map(|subtitle| subtitle.id.as_str()).collect();
        assert_eq!(ids, ["30:en", "20:en", "1:en"]);
    }

    #[test]
    fn quota_spent_blocks_downloads_until_reset() {
        let reset = r#"{"remaining":0,"reset_time_utc":"2026-12-18T12:00:00.000Z"}"#.as_bytes();
        let until = 1_797_595_200;
        assert_eq!(epoch("1970-01-02T00:00:00.000Z"), Some(86_400));
        assert_eq!(epoch("2026-12-18T12:00:00.000Z"), Some(until));
        assert_eq!(spent_until(200, reset, until - 60), Some(until));
        let refused = br#"{"requests":100,"remaining":0,"reset_time_utc":"2026-12-18T12:00:00.000Z"}"#;
        assert_eq!(spent_until(406, refused, until - 60), Some(until));
        assert_eq!(spent_until(406, b"<html>", until - 60), Some(until - 60 + DAY));
        assert_eq!(spent_until(200, br#"{"remaining":97}"#, until - 60), None);
        let account = Settings { api_key: "k".into(), username: "u".into(), password: "p".into(), machine_translated: false };
        let spent = until.to_string();
        assert!(refusal(&account, until - 60, Some(spent.as_str())).is_some_and(|reason| reason.contains("paused until")));
        assert_eq!(refusal(&account, until, Some(spent.as_str())), None);
    }

    #[test]
    fn download_without_account_is_refused_before_any_call() {
        let anonymous = Settings { api_key: "k".into(), username: String::new(), password: String::new(), machine_translated: false };
        assert!(refusal(&anonymous, 0, None).is_some_and(|reason| reason.contains("username and password")));
    }

    #[test]
    fn search_answer_becomes_one_subtitle_per_file() {
        let body = br#"{"data":[
            {"id":"1","attributes":{"release":"Movie.2020.BluRay","hearing_impaired":true,"download_count":4,
                "files":[{"file_id":123,"file_name":"a.srt"}]}},
            {"id":"2","attributes":{"release":"","hearing_impaired":false,"files":[{"file_id":456,"file_name":"b.srt"}]}},
            {"id":"3","attributes":{"release":"none","files":[]}}
        ]}"#;
        let found = subtitles(body, "fr").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].id.as_str(), found[0].name.as_str(), found[0].hearing_impaired), ("123:fr", "Movie.2020.BluRay", true));
        assert_eq!((found[1].id.as_str(), found[1].name.as_str(), found[1].language.as_str()), ("456:fr", "b.srt", "fr"));
    }
}
