//! Where to watch: the services that offer a movie or series in the user's country, from TMDB's watch providers.

mod offers;
mod tmdb;

use larafin_sdk::{Extension, Request, Response, host, settings};
use serde::Deserialize;

use offers::Answer;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    tmdb_key: String,
    region: String,
    types: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { tmdb_key: String::new(), region: String::new(), types: "flatrate,free,ads,rent,buy".into() }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Item {
    #[serde(rename = "Type")]
    kind: String,
    provider_ids: Ids,
}

#[derive(Deserialize, Default)]
struct Ids {
    #[serde(rename = "Tmdb")]
    tmdb: Option<String>,
}

struct WhereToWatch;

impl Extension for WhereToWatch {
    fn handle(request: Request) -> Response {
        if request.user.is_none() {
            return Response::text(401, "sign in first");
        }
        let Some(id) = request.path.strip_prefix("/item/").filter(|_| request.method == "GET") else { return Response::text(404, "not found") };
        if !is_id(id) {
            return Response::text(400, "not an id");
        }
        answer(&request, id).unwrap_or_else(|e| Response::text(500, &e))
    }
}

fn answer(request: &Request, id: &str) -> Result<Response, String> {
    let Some(item) = item(id)? else { return Ok(Response::text(404, "no such title")) };
    let kind = match item.kind.as_str() {
        "Movie" => "movie",
        "Series" => "tv",
        _ => return Ok(Response::text(404, "only movies and series have providers")),
    };
    let Some(tmdb) = item.provider_ids.tmdb.filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())) else {
        return Ok(Response::json(&Answer { link: None, offers: Vec::new() }));
    };
    let settings = settings::<Settings>()?;
    let key = settings.tmdb_key.trim();
    if key.is_empty() {
        return Ok(Response::text(503, "the TMDB key is not set"));
    }
    let region = offers::region(request.param("region").as_deref(), &settings.region);
    Ok(match tmdb::providers(kind, &tmdb, key) {
        Ok(raw) => Response::json(&offers::answer(&raw, &region, &offers::kinds(&settings.types))),
        Err(e) => Response::text(502, &e),
    })
}

/// The item's id as Jellyfin writes it: hexadecimal, with or without dashes.
fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn item(id: &str) -> Result<Option<Item>, String> {
    let answer = host::api(&Request::get(&format!("/Items/{id}")))?;
    if answer.status == 404 {
        return Ok(None);
    }
    answer.parse().map(Some)
}

larafin_sdk::export!(WhereToWatch);

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_hexadecimal_with_or_without_dashes() {
        assert!(super::is_id("0123abcdef0123456789abcdef012345"));
        assert!(super::is_id("01234567-89ab-cdef-0123-456789abcdef"));
        assert!(!super::is_id(""));
        assert!(!super::is_id("../etc"));
        assert!(!super::is_id("xyz"));
    }
}
