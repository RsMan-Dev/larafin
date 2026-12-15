//! Finds a movie's or an episode's subtitles on OpenSubtitles.com and downloads one as SRT.

use std::collections::{BTreeMap, HashMap};

use larafin_sdk::{Extension, Request, Response, SubtitleFile, SubtitleInfo, host};
use serde::Deserialize;
use serde_json::{Value, json};

const API: &str = "https://api.opensubtitles.com/api/v1";
const AGENT: &str = "larafin v1.0";
const LIMIT: usize = 30;
const MISS: u32 = 3 * 24 * 3600;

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

#[derive(Deserialize)]
struct Link {
    link: Option<String>,
    message: Option<String>,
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
        }
        "Episode" => {
            let (key, id) = title_id(&item.series_provider_ids, true)?;
            params.insert(key, id);
            params.insert("season_number".to_owned(), item.parent_index_number?.to_string());
            params.insert("episode_number".to_owned(), item.index_number?.to_string());
        }
        _ => return None,
    }
    Some(params.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("&"))
}

fn subtitles(body: &[u8], language: &str) -> Result<Vec<SubtitleInfo>, String> {
    let search: Search = serde_json::from_slice(body).map_err(|e| e.to_string())?;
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

fn download(settings: &Settings, file_id: u64, token: Option<&str>) -> Result<Response, String> {
    let base = match stored("base_url") {
        Some(domain) if !domain.is_empty() && domain != "api.opensubtitles.com" => format!("https://{domain}/api/v1"),
        _ => API.to_owned(),
    };
    let mut request = Request::post_json(&format!("{base}/download"), &json!({"file_id": file_id, "sub_format": "srt"}));
    if let Some(token) = token {
        request = request.with_header("Authorization", &format!("Bearer {token}"));
    }
    send(settings, request)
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
        let signed = !settings.username.is_empty() && !settings.password.is_empty();
        let token = match signed.then(|| stored("token")).flatten() {
            Some(token) => Some(token),
            None if signed => Some(login(&settings)?),
            None => None,
        };
        let mut response = download(&settings, file_id, token.as_deref())?;
        if response.status == 401 && signed {
            let token = login(&settings)?;
            response = download(&settings, file_id, Some(&token))?;
        }
        let link: Link = serde_json::from_slice(&check(response)?.body).map_err(|e| e.to_string())?;
        let Some(url) = link.link else {
            return Err(link.message.unwrap_or_else(|| "OpenSubtitles gave no link".into()));
        };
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
            Some("ai_translated=exclude&imdb_id=133093&languages=en&machine_translated=exclude")
        );
        let tmdb = item(r#"{"Type":"Movie","ProviderIds":{"Imdb":"tt","Tmdb":"603"}}"#);
        assert_eq!(search_query(&tmdb, "eng", true).as_deref(), Some("languages=en&tmdb_id=603"));
    }

    #[test]
    fn episode_query_uses_the_show_ids_and_numbers() {
        let episode = item(
            r#"{"Type":"Episode","ParentIndexNumber":1,"IndexNumber":2,"ProviderIds":{"Tmdb":"9"},"SeriesProviderIds":{"Imdb":"tt0903747"}}"#,
        );
        assert_eq!(
            search_query(&episode, "fre", true).as_deref(),
            Some("episode_number=2&languages=fr&parent_imdb_id=903747&season_number=1")
        );
        let unnumbered = item(r#"{"Type":"Episode","SeriesProviderIds":{"Tmdb":"1396"}}"#);
        assert_eq!(search_query(&unnumbered, "fre", true), None);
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
