//! Improvements of the web client that each user switches on: keyboard shortcuts and a random unseen title.

mod prefs;

use larafin_sdk::{Extension, Request, Response, host};
use serde::Deserialize;
use serde_json::{Value, json};

/// The Jellyfin item types a random title is drawn from, for the `type` of `/random`.
fn item_types(kind: &str) -> Option<&'static str> {
    match kind {
        "Movie" => Some("Movie"),
        "Series" => Some("Series"),
        "Any" => Some("Movie,Series"),
        _ => None,
    }
}

/// Jellyfin shuffles the listing itself (`SortBy=Random`), so one item is one random pick.
fn random_path(user: &str, types: &str) -> String {
    format!("/Users/{user}/Items?Recursive=true&IncludeItemTypes={types}&IsPlayed=false&SortBy=Random&Limit=1")
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listing {
    items: Vec<Value>,
}

fn first_id(listing: &Listing) -> Option<String> {
    listing.items.first().and_then(|item| item["Id"].as_str()).map(str::to_owned)
}

fn random(user: &str, types: &str) -> Result<Option<String>, String> {
    let listing: Listing = host::api(&Request::get(&random_path(user, types)))?.parse()?;
    Ok(first_id(&listing))
}

struct Enhanced;

impl Extension for Enhanced {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/prefs") => Response::json(&prefs::load(&user)),
            ("POST", "/prefs") => match prefs::parse(&request.body).and_then(|p| prefs::save(&user, &p).map(|()| p)) {
                Ok(saved) => Response::json(&saved),
                Err(e) => Response::text(400, &e),
            },
            ("GET", "/random") => {
                let Some(types) = request.param("type").as_deref().and_then(item_types) else {
                    return Response::text(400, "type is Movie, Series or Any");
                };
                match random(&user, types) {
                    Ok(Some(id)) => Response::json(&json!({ "Id": id })),
                    Ok(None) => Response::text(404, "no unseen title"),
                    Err(e) => Response::text(502, &e),
                }
            }
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Enhanced);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_is_a_movie_or_a_series_and_others_are_refused() {
        assert_eq!(item_types("Any"), Some("Movie,Series"));
        assert_eq!(item_types("Movie"), Some("Movie"));
        assert_eq!(item_types("Episode"), None);
    }

    #[test]
    fn random_listing_asks_unseen_titles_in_random_order() {
        assert_eq!(
            random_path("u1", "Movie"),
            "/Users/u1/Items?Recursive=true&IncludeItemTypes=Movie&IsPlayed=false&SortBy=Random&Limit=1"
        );
    }

    #[test]
    fn the_pick_is_the_first_item_or_none() {
        let one: Listing = serde_json::from_str(r#"{"Items":[{"Id":"a"}],"TotalRecordCount":1}"#).unwrap();
        let none: Listing = serde_json::from_str(r#"{"Items":[]}"#).unwrap();
        assert_eq!(first_id(&one).as_deref(), Some("a"));
        assert_eq!(first_id(&none), None);
    }
}
