//! Forwards the client's reads to Seerr with the admin key, and files requests as the Seerr account of
//! the signed-in user, never as the admin.

use larafin_sdk::{Extension, Request, Response, host};
use serde::{Deserialize, Serialize};

/// The only Seerr paths the key is lent for.
const READABLE: [&str; 6] = ["/discover/", "/search/", "/movie/", "/tv/", "/person/", "/genres/"];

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
    name: String,
}

#[derive(Deserialize)]
struct Users {
    results: Vec<SeerrUser>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeerrUser {
    id: u64,
    jellyfin_username: Option<String>,
    username: Option<String>,
    display_name: Option<String>,
}

fn readable(path: &str) -> bool {
    !path.contains("..") && READABLE.iter().any(|p| path.starts_with(p) || path == p.trim_end_matches('/'))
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

/// The Seerr account whose name is the caller's.
/// Seerr's own refusal (unreachable, not set up) or a 403 when no account has the caller's name.
fn account(settings: &Settings) -> Result<Result<u64, Response>, String> {
    let me: Me = host::api(&Request::get("/Users/Me"))?.parse()?;
    let answer = seerr(settings, Request::get("/user?take=1000"))?;
    if answer.status != 200 {
        return Ok(Err(answer));
    }
    let users: Users = answer.parse()?;
    let same = |name: &Option<String>| name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&me.name));
    let found = users.results.iter().find(|u| same(&u.jellyfin_username) || same(&u.username) || same(&u.display_name));
    Ok(found.map(|u| u.id).ok_or_else(|| Response::text(403, "no Seerr account has your name")))
}

fn seasons(wanted: &Wanted) -> Option<Seasons> {
    (wanted.media_type == "tv").then(|| if wanted.seasons.is_empty() { Seasons::All("all") } else { Seasons::These(wanted.seasons.clone()) })
}

/// The caller's own requests, newest first.
fn mine(settings: &Settings) -> Result<Response, String> {
    let user = match account(settings)? {
        Ok(user) => user,
        Err(refused) => return Ok(refused),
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
        Err(refused) => return Ok(refused),
    };
    let filed = Filed { media_type: &wanted.media_type, media_id: wanted.media_id, seasons: seasons(&wanted) };
    seerr(settings, Request::post_json("/request", &filed).with_header("x-api-user", &user.to_string()))
}

fn forwarded(answer: Response) -> Response {
    let kind = answer.header("content-type").unwrap_or("application/json").to_owned();
    let mut out = Response::new(answer.status, &kind, answer.body);
    if out.status == 200 {
        out.headers.push(("cache-control".into(), "private, max-age=300".into()));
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
            ("GET", path) if readable(path) => seerr(&settings, Request::get(&format!("{path}?{}", request.query))),
            _ => Ok(Response::text(404, "not found")),
        };
        answer.map(forwarded).unwrap_or_else(|e| Response::text(502, &e))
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
    fn a_show_asks_for_the_seasons_chosen_or_all() {
        let wanted = |media_type: &str, seasons: Vec<u32>| super::Wanted { media_type: media_type.into(), media_id: 1, seasons };
        assert_eq!(super::seasons(&wanted("movie", vec![])), None);
        assert_eq!(super::seasons(&wanted("tv", vec![])), Some(super::Seasons::All("all")));
        assert_eq!(serde_json::to_string(&super::seasons(&wanted("tv", vec![1, 3]))).unwrap(), "[1,3]");
    }
}
