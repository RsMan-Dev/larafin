//! TheMovieDb's HTTP API: the requests, the image URLs they name and the years of their dates.

use laravel::http::client;
use larafin_settings::Tmdb;
use serde_json::Value;

pub(crate) const IMAGES: &str = "https://image.tmdb.org/t/p/";

/// The TMDB collection behind a Jellyfin kind, as `BoxSet` or as the router spells it, `box_set`.
pub fn path(kind: &str) -> Option<&'static str> {
    match kind.replace('_', "").to_ascii_lowercase().as_str() {
        "movie" | "trailer" => Some("movie"),
        "series" => Some("tv"),
        "boxset" => Some("collection"),
        "person" => Some("person"),
        _ => None,
    }
}

// Value: a TMDB response read field by field, most of them optional.
pub async fn fetch(tmdb: &Tmdb, path: &str, query: &[(&str, String)]) -> laravel::Result<Value> {
    let key = tmdb.key.as_str();
    let mut request = client::get(format!("{}/{path}", tmdb.url.trim_end_matches('/'))).query(query);
    // A v4 read token is a JWT; a v3 key goes in the query string.
    request = if key.starts_with("eyJ") { request.token(key) } else { request.query([("api_key", key)]) };
    let response = request.await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(if response.status() == 404 { 404 } else { 502 }));
    }
    response.json::<Value>().map_err(|_| laravel::abort(502))
}

// Value: a TMDB response read field by field, most of them optional.
pub fn image(file: &Value, size: &str) -> Option<String> {
    file.as_str().map(|f| format!("{IMAGES}{size}{f}"))
}

pub fn year(date: &Value) -> Option<i32> {
    date.as_str()?.get(..4)?.parse().ok()
}

