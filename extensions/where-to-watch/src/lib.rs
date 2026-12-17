//! Where to watch: the services that offer a movie or series in the user's country, from TMDB's watch providers.

mod offers;
mod tmdb;

use larafin_sdk::{Extension, Request, Response, cached_json, host, settings};
use serde::{Deserialize, Serialize};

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

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Item {
    #[serde(rename = "Type")]
    kind: String,
    provider_ids: Ids,
}

#[derive(Serialize, Deserialize, Default)]
struct Ids {
    #[serde(rename = "Tmdb")]
    tmdb: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Listing {
    items: Vec<Item>,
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
    let user = request.user.as_deref().unwrap_or_default();
    let Some(item) = item(user, id)? else { return Ok(Response::text(404, "no such title")) };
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
        Err(e) if e == tmdb::REFUSED => Response::text(400, &e),
        Err(e) if e == tmdb::DOWN => Response::json(&Answer { link: None, offers: Vec::new() }),
        Err(e) => Response::text(502, &e),
    })
}

/// The item's id as Jellyfin writes it: hexadecimal, with or without dashes.
fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The type and TMDB id of an item the user can see, kept five minutes per user and item; none when it is not visible.
fn item(user: &str, id: &str) -> Result<Option<Item>, String> {
    cached_json(&format!("item:{user}:{id}"), 300, || {
        let answer = host::api(&Request::get(&format!("/Items?Ids={id}&Fields=ProviderIds")))?;
        if answer.status == 404 {
            return Ok(None);
        }
        let listing: Listing = answer.parse()?;
        Ok(listing.items.into_iter().next())
    })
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

    #[test]
    fn the_listing_gives_the_type_and_tmdb_id_or_nothing() {
        let listing: super::Listing = serde_json::from_str(r#"{"Items":[{"Type":"Movie","ProviderIds":{"Tmdb":"550"}}],"TotalRecordCount":1}"#).unwrap();
        let item = listing.items.into_iter().next().unwrap();
        assert_eq!((item.kind.as_str(), item.provider_ids.tmdb.as_deref()), ("Movie", Some("550")));
        let empty: super::Listing = serde_json::from_str(r#"{"Items":[],"TotalRecordCount":0}"#).unwrap();
        assert!(empty.items.is_empty());
    }
}
