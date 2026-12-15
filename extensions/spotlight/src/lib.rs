//! The titles of the home page's carousel, chosen from the signed-in user's own library through larafin's API.

mod pick;

use larafin_sdk::{Extension, Request, Response, host};
use pick::Order;
use serde::Deserialize;
use serde_json::Value;

const FIELDS: &str = "Overview,Genres,CommunityRating,ProductionYear,BackdropImageTags,ImageTags,RunTimeTicks,UserData";
/// shortcut: the pool is the newest, the favorites or the first titles by name; a random pick never reaches past them, a bigger library pages through its titles.
const POOL: usize = 500;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    count: f64,
    source: String,
    hide_played: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { count: 10.0, source: "recent".into(), hide_played: true }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listing {
    items: Vec<Value>,
}

fn api(path: &str) -> Result<Listing, String> {
    host::api(&Request::get(path))?.parse()
}

/// The BoxSet named `name`, its id.
fn collection(user: &str, name: &str) -> Result<Option<String>, String> {
    let sets = api(&format!("/Users/{user}/Items?Recursive=true&IncludeItemTypes=BoxSet&Limit={POOL}"))?;
    Ok(sets.items.iter().find(|s| s["Name"].as_str() == Some(name)).and_then(|s| s["Id"].as_str()).map(str::to_owned))
}

fn spotlight(user: &str, settings: &Settings) -> Result<Vec<Value>, String> {
    let (query, order) = match settings.source.strip_prefix("collection:") {
        Some(name) => match collection(user, name)? {
            Some(id) => (format!("ParentId={id}&SortBy=SortName"), Order::Api),
            None => return Ok(Vec::new()),
        },
        None => match settings.source.as_str() {
            "favorites" => ("IsFavorite=true&SortBy=SortName".to_owned(), Order::Api),
            "random" => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
                ("SortBy=SortName".to_owned(), Order::Seeded(pick::hourly_seed(user, now)))
            }
            _ => ("SortBy=DateCreated&SortOrder=Descending".to_owned(), Order::Newest),
        },
    };
    let played = if settings.hide_played { "&IsPlayed=false" } else { "" };
    let count = settings.count as usize;
    // A random pick shuffles the whole pool; the other sources read pages until `count` titles have a backdrop.
    let page = if matches!(order, Order::Seeded(_)) { POOL } else { count.max(20) };
    let mut found = Vec::new();
    for start in (0..POOL).step_by(page) {
        let listing = api(&format!(
            "/Users/{user}/Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields={FIELDS}&EnableUserData=true&StartIndex={start}&Limit={page}&{query}{played}"
        ))?;
        let last = listing.items.len() < page;
        found.extend(listing.items.into_iter().filter(|i| pick::eligible(i, settings.hide_played)));
        if last || found.len() >= count {
            break;
        }
    }
    Ok(pick::pick(found, order, count, settings.hide_played))
}

struct Spotlight;

impl Extension for Spotlight {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/items") => {
                let settings: Settings = larafin_sdk::settings().unwrap_or_default();
                spotlight(&user, &settings).map_or_else(|e| Response::text(502, &e), |items| Response::json(&items))
            }
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Spotlight);
