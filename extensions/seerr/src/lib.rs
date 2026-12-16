//! Forwards the client's reads to Seerr with the admin key, and files requests as the Seerr account of
//! the signed-in user, never as the admin.

use larafin_sdk::{Extension, Request, Response, host};
use serde::{Deserialize, Serialize};

/// The only Seerr paths the key is lent for.
const READABLE: [&str; 6] = ["/discover/", "/search/", "/movie/", "/tv/", "/person/", "/genres/"];
/// Seconds that larafin keeps a Seerr answer common to all users, and a caller's Seerr account id.
const KEPT: u32 = 300;

/// A Seerr answer as kept in larafin's cache.
#[derive(Serialize, Deserialize)]
struct Kept {
    kind: String,
    body: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Settings {
    url: String,
    api_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wanted {
    media_type: String,
    media_id: u64,
    /// A show's season numbers; none asks for them all.
    #[serde(default)]
    seasons: Vec<u32>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(untagged)]
enum Seasons {
    All(&'static str),
    These(Vec<u32>),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Filed<'a> {
    media_type: &'a str,
    media_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    seasons: Option<Seasons>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Me {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Import {
    jellyfin_user_ids: Vec<String>,
}

#[derive(Deserialize)]
struct Users {
    results: Vec<SeerrUser>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeerrUser {
    id: u64,
    #[serde(rename = "jellyfinUserId")]
    jellyfin_user_id: Option<String>,
    jellyfin_username: Option<String>,
    username: Option<String>,
    display_name: Option<String>,
}

/// Only letters, digits, `/`, `_` and `-` in a path: anything else is refused, never decoded.
fn plain(path: &str) -> bool {
    path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
}

fn readable(path: &str) -> bool {
    plain(path) && READABLE.iter().any(|p| path.starts_with(p) || path == p.trim_end_matches('/'))
}

/// Personal answers are kept by the browser only.
fn cache_control(path: &str) -> &'static str {
    if ["/request", "/user", "/my-requests"].iter().any(|p| path.starts_with(p)) { "no-store" } else { "private, max-age=300" }
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn seerr(settings: &Settings, mut request: Request) -> Result<Response, String> {
    if settings.url.is_empty() || settings.api_key.is_empty() {
        return Ok(Response::text(503, "Seerr is not set up"));
    }
    // An unreachable Seerr is asked again a minute later, not by every row of every home.
    // Per address, so a corrected URL is tried at once; the value is until when, in seconds since 1970.
    let down = format!("down:{}", settings.url);
    if host::get(&down).and_then(|b| String::from_utf8(b).ok()?.parse::<u64>().ok()).is_some_and(|until| until > now()) {
        return Ok(Response::text(503, "Seerr is unreachable"));
    }
    request.path = format!("{}/api/v1{}", settings.url.trim_end_matches('/'), request.path);
    let answer = host::fetch(&request.with_header("x-api-key", &settings.api_key).with_header("accept", "application/json"));
    answer.or_else(|e| {
        host::set(&down, (now() + 60).to_string().as_bytes());
        host::log(larafin_sdk::LogLevel::Warn, &format!("Seerr unreachable, paused for a minute: {e}"));
        Ok(Response::text(503, "Seerr is unreachable"))
    })
}

/// Seerr's refusal as a 502 with its message; 503 (Seerr down or not set up) stays as it is.
fn refused(answer: Response) -> Response {
    if answer.status == 503 {
        return answer;
    }
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    let message = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["message"].as_str().map(str::to_owned)).unwrap_or(text);
    Response::text(502, if message.is_empty() { "Seerr refused" } else { &message })
}

/// The Seerr account of the caller, linked by its Jellyfin id, else by its name.
/// Seerr's own refusal (unreachable, not set up) or a 403 when no account is linked to the caller.
fn account(settings: &Settings) -> Result<Result<u64, Response>, String> {
    let me: Me = host::api(&Request::get("/Users/Me"))?.parse()?;
    let key = format!("seerr-account:{}", me.id);
    if let Some(id) = host::cache_get(&key).and_then(|id| id.parse().ok()) {
        return Ok(Ok(id));
    }
    let answer = seerr(settings, Request::get("/user?take=1000"))?;
    if answer.status != 200 {
        return Ok(Err(refused(answer)));
    }
    let users: Users = answer.parse()?;
    let jellyfin = me.id.replace('-', "").to_lowercase();
    let same = |name: &Option<String>| name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&me.name));
    let by_name = |u: &&SeerrUser| same(&u.jellyfin_username) || same(&u.username) || same(&u.display_name);
    let found = users.results.iter().find(|u| linked(u, &jellyfin)).or_else(|| users.results.iter().find(by_name)).map(|u| u.id);
    let id = match found {
        Some(id) => id,
        None => match imported(settings, &jellyfin)? {
            Ok(id) => id,
            Err(refusal) => return Ok(Err(refusal)),
        },
    };
    host::cache_put(&key, &id.to_string(), KEPT);
    Ok(Ok(id))
}

fn linked(user: &SeerrUser, jellyfin: &str) -> bool {
    user.jellyfin_user_id.as_deref().is_some_and(|j| j.replace('-', "").to_lowercase() == jellyfin)
}

/// Seerr learns a Jellyfin user only when asked: the account it creates for the caller, else a 403.
fn imported(settings: &Settings, jellyfin: &str) -> Result<Result<u64, Response>, String> {
    let import = Import { jellyfin_user_ids: vec![jellyfin.to_owned()] };
    let answer = seerr(settings, Request::post_json("/user/import-from-jellyfin", &import))?;
    if !(200..300).contains(&answer.status) {
        return Ok(Err(refused(answer)));
    }
    let created: Vec<SeerrUser> = answer.parse()?;
    Ok(imported_id(&created, jellyfin).ok_or_else(|| Response::text(403, "no Seerr account is linked to your user")))
}

fn imported_id(created: &[SeerrUser], jellyfin: &str) -> Option<u64> {
    created.iter().find(|u| linked(u, jellyfin)).map(|u| u.id)
}

/// A readable Seerr answer, kept for every user alike: only a 200 with text is kept.
fn shared(settings: &Settings, path: &str, query: &str) -> Result<Response, String> {
    let key = format!("seerr:{}{path}?{query}", settings.url);
    if let Some(kept) = host::cache_get(&key).and_then(|text| serde_json::from_str::<Kept>(&text).ok()) {
        return Ok(Response::new(200, &kept.kind, kept.body.into_bytes()));
    }
    let answer = seerr(settings, Request::get(&format!("{path}?{query}")))?;
    if let (200, Some(kind), Ok(body)) = (answer.status, answer.header("content-type"), std::str::from_utf8(&answer.body)) {
        let kept = Kept { kind: kind.into(), body: body.into() };
        if let Ok(text) = serde_json::to_string(&kept) {
            host::cache_put(&key, &text, KEPT);
        }
    }
    Ok(answer)
}

fn seasons(wanted: &Wanted) -> Option<Seasons> {
    (wanted.media_type == "tv").then(|| if wanted.seasons.is_empty() { Seasons::All("all") } else { Seasons::These(wanted.seasons.clone()) })
}

/// The caller's own requests, newest first.
fn mine(settings: &Settings) -> Result<Response, String> {
    let user = match account(settings)? {
        Ok(user) => user,
        Err(refusal) => return Ok(refusal),
    };
    seerr(settings, Request::get(&format!("/request?take=50&skip=0&filter=all&sort=added&requestedBy={user}")))
}

fn file(settings: &Settings, request: &Request) -> Result<Response, String> {
    let wanted: Wanted = request.json()?;
    if wanted.media_type != "movie" && wanted.media_type != "tv" {
        return Ok(Response::text(422, "mediaType is movie or tv"));
    }
    let user = match account(settings)? {
        Ok(user) => user,
        Err(refusal) => return Ok(refusal),
    };
    let filed = Filed { media_type: &wanted.media_type, media_id: wanted.media_id, seasons: seasons(&wanted) };
    let answer = seerr(settings, Request::post_json("/request", &filed).with_header("x-api-user", &user.to_string()))?;
    Ok(if (200..300).contains(&answer.status) { answer } else { refused(answer) })
}

fn forwarded(answer: Response, cache: &str) -> Response {
    let kind = answer.header("content-type").unwrap_or("application/json").to_owned();
    let mut out = Response::new(answer.status, &kind, answer.body);
    if out.status == 200 {
        out.headers.push(("cache-control".into(), cache.into()));
    }
    out
}

struct Seerr;

impl Extension for Seerr {
    fn handle(request: Request) -> Response {
        let settings: Settings = match larafin_sdk::settings() {
            Ok(s) => s,
            Err(e) => return Response::text(500, &e),
        };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/request") => file(&settings, &request),
            ("GET", "/my-requests") => mine(&settings),
            ("GET", path) if !plain(path) => Ok(Response::text(400, "the path has characters not allowed")),
            ("GET", path) if readable(path) => shared(&settings, path, &request.query),
            _ => Ok(Response::text(404, "not found")),
        };
        let cache = cache_control(&request.path);
        answer.map(|a| forwarded(a, cache)).unwrap_or_else(|e| Response::text(502, &e))
    }
}

larafin_sdk::export!(Seerr);

#[cfg(test)]
mod tests {
    #[test]
    fn only_reads_are_lent_the_key() {
        for path in ["/search", "/discover/trending", "/movie/550/recommendations", "/person/287/combined_credits"] {
            assert!(super::readable(path), "{path}");
        }
        for path in ["/user", "/settings/main", "/request", "/searchx", "/movie/../user"] {
            assert!(!super::readable(path), "{path}");
        }
    }

    #[test]
    fn encoded_or_dotted_paths_are_refused() {
        assert!(super::readable("/movie/123"));
        assert!(!super::plain("/movie/%252e%252e/user"));
        assert!(!super::readable("/movie/%252e%252e/user"));
    }

    #[test]
    fn personal_answers_are_not_shared_by_caches() {
        assert_eq!(super::cache_control("/request"), "no-store");
        assert_eq!(super::cache_control("/user/3/settings"), "no-store");
        assert_eq!(super::cache_control("/my-requests"), "no-store");
        assert_eq!(super::cache_control("/movie/123"), "private, max-age=300");
    }

    #[test]
    fn a_show_asks_for_the_seasons_chosen_or_all() {
        let wanted = |media_type: &str, seasons: Vec<u32>| super::Wanted { media_type: media_type.into(), media_id: 1, seasons };
        assert_eq!(super::seasons(&wanted("movie", vec![])), None);
        assert_eq!(super::seasons(&wanted("tv", vec![])), Some(super::Seasons::All("all")));
        assert_eq!(serde_json::to_string(&super::seasons(&wanted("tv", vec![1, 3]))).unwrap(), "[1,3]");
    }

    #[test]
    fn the_import_asks_for_the_caller_by_jellyfin_id() {
        let import = super::Import { jellyfin_user_ids: vec!["329a4cda".into()] };
        assert_eq!(serde_json::to_string(&import).unwrap(), r#"{"jellyfinUserIds":["329a4cda"]}"#);
    }

    #[test]
    fn the_imported_account_is_the_caller_s() {
        let created: Vec<super::SeerrUser> = serde_json::from_str(
            r#"[{"id":7,"jellyfinUserId":"aaaa","username":"x"},{"id":9,"jellyfinUserId":"329a4cda-0000","username":"me"}]"#,
        )
        .unwrap();
        assert_eq!(super::imported_id(&created, "329a4cda0000"), Some(9));
        assert_eq!(super::imported_id(&created, "bbbb"), None);
    }
}
