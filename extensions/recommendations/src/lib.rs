//! Recommendation shelves for the home page, from the user's own history read through larafin's API and,
//! when a TMDB key is set, outside popularity. The plan of the day is kept per user and rebuilt after a
//! playback, a title hidden, or a change of settings.

mod model;
mod shelves;
mod tmdb;

use std::collections::{HashMap, HashSet};

use larafin_sdk::{Event, EventKind, Extension, Request, Response, host};
use model::{Dto, Item, Profile, Weights};
use serde::{Deserialize, Serialize};
use shelves::{Builder, Rng, Shelf};
use tmdb::{Source, Tmdb, fuse};

const FIELDS: &str = "Genres,Tags,Studios,People,ProviderIds,DateCreated,ProductionYear";

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    tmdb_key: String,
    region: String,
    language: String,
    shelves: String,
    per_page: f64,
    popularity_sources: String,
    temperature: f64,
    diversity: f64,
    #[serde(flatten)]
    weights: Weights,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tmdb_key: String::new(),
            region: "FR".into(),
            language: "fr-FR".into(),
            shelves: "for-you\nbecause 3\ngenre 2\npopular netflix prime disney canal\nnew\nperson 1\ngems\ncombo 2\nstart\nshort\nstudio 1\ndecade 1\npopular top\nbecause *\ngenre *\ncombo *\ntag *\nperson *\nstudio *".into(),
            per_page: 6.0,
            popularity_sources: "trending".into(),
            temperature: 0.3,
            diversity: 0.3,
            weights: Weights::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listing {
    items: Vec<Dto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Count {
    total_record_count: u64,
    #[serde(default)]
    items: Vec<Dto>,
}

/// Changes when a title is watched, unwatched, liked or added: counts and the last title watched, far cheaper
/// than the listing.
/// shortcut: one favorite swapped for another keeps the counts, until the next day or the next playback.
fn fingerprint() -> String {
    let count = |query: &str| {
        let found = api::<Count>(&format!("/Items?Recursive=true&IncludeItemTypes=Movie,Series&{query}"));
        found.map_or_else(|_| "?".into(), |c| format!("{}{}", c.total_record_count, c.items.first().map_or("", |i| i.id.as_str())))
    };
    format!("{}/{}/{}", count("Limit=0"), count("Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Limit=1"), count("Filters=IsFavorite&Limit=0"))
}

/// A library item id, as larafin writes them.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Serialize, Deserialize)]
struct Plan {
    stamp: String,
    pages: Vec<Vec<Shelf>>,
    /// Made while TMDB was paused: rebuilt once the pause ends (seconds since 1970), 0 for a full plan.
    #[serde(default)]
    until: u64,
}

#[derive(Serialize)]
struct Page<'a> {
    shelves: &'a [Shelf],
    more: bool,
}

fn today() -> f64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (now.as_secs() / 86_400) as f64
}

fn load<T: for<'de> Deserialize<'de> + Default>(key: &str) -> T {
    host::get(key).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store<T: Serialize>(key: &str, value: &T) {
    host::set(key, &serde_json::to_vec(value).unwrap_or_default());
}

fn api<T: for<'de> Deserialize<'de>>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

/// Every shelf of the day, in order, cut into pages; `views` the libraries whose own shelves join the mix.
fn plan(user: &str, settings: &Settings, views: &[String]) -> Result<(Vec<Vec<Shelf>>, u64), String> {
    let day = today();
    let hidden: HashSet<String> = load(&format!("hidden:{user}"));
    let mut shown: HashMap<String, u32> = load(&format!("shown:{user}"));
    let listing: Listing = api(&format!("/Items?Recursive=true&IncludeItemTypes=Movie,Series&EnableImages=false&EnableUserData=true&Fields={FIELDS}"))?;
    let items: Vec<Item> = listing.items.into_iter().map(|d| Item::from(d, day, &hidden)).collect();
    let known: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let before = shown.len();
    shown.retain(|id, _| known.contains(id.as_str()));
    if shown.len() < before {
        store(&format!("shown:{user}"), &shown);
    }
    let profile = Profile::new(&items, &settings.weights);
    let tmdb = Tmdb::new(&settings.tmdb_key, &settings.region, &settings.language, day as i64);
    let sources: Vec<Source> = settings.popularity_sources.split([',', ' ']).filter(|s| !s.is_empty()).map(Source::parse).collect();
    let popular = fuse(&sources.iter().map(|s| (tmdb.ranked(s), s.weight)).collect::<Vec<_>>());
    let scores = items
        .iter()
        .map(|i| profile.score(i, i.tmdb.as_deref().and_then(|t| popular.get(t)).copied().unwrap_or(0.0), shown.get(&i.id).copied().unwrap_or(0)))
        .collect();
    let mut builder = Builder { items: &items, profile: &profile, tmdb: &tmdb, scores, rng: Rng::seeded(&format!("{user}{day}")), temperature: settings.temperature, diversity: settings.diversity, index: shelves::index(&items) };
    let mut all: Vec<Shelf> = Vec::new();
    for line in shelves::lines(&settings.shelves) {
        for mut shelf in builder.line(&line) {
            if all.iter().all(|s| s.key != shelf.key) {
                shelf.score = builder.rank(&shelf.picked);
                all.push(shelf);
            }
        }
    }
    let index: HashMap<&str, usize> = items.iter().enumerate().map(|(n, i)| (i.id.as_str(), n)).collect();
    for view in views {
        let latest: Vec<Dto> = api(&format!("/Items/Latest?ParentId={view}&Limit=16&EnableImages=false")).unwrap_or_default();
        let picked: Vec<usize> = latest.iter().filter_map(|d| index.get(d.id.as_str()).copied()).collect();
        let score = if picked.is_empty() { 0.0 } else { builder.rank(&picked) };
        all.push(Shelf { key: format!("latest:{view}"), title: String::new(), items: Vec::new(), picked: Vec::new(), score });
    }
    Ok((shelves::pages(all, &items, settings.per_page as usize), tmdb.down.get()))
}

fn home(user: &str, request: &Request) -> Result<Response, String> {
    let settings: Settings = larafin_sdk::settings().unwrap_or_else(|e| {
        host::log(larafin_sdk::LogLevel::Warn, &format!("settings unreadable, defaults used: {e}"));
        Settings::default()
    });
    let page: usize = request.param("page").and_then(|p| p.parse().ok()).unwrap_or(0);
    let views: Vec<String> = request.param("views").unwrap_or_default().split(',').filter(|v| is_id(v)).map(str::to_owned).collect();
    let stamp = format!("{}|{}|{}|{}", today(), host::settings(), views.join(","), fingerprint());
    let key = format!("plan:{user}");
    let kept: Option<Plan> = host::get(&key).and_then(|b| serde_json::from_slice(&b).ok());
    let pages = match kept.filter(|p| p.stamp == stamp && (p.until == 0 || tmdb::now() < p.until)) {
        Some(plan) => plan.pages,
        None => {
            let (pages, until) = plan(user, &settings, &views)?;
            store(&key, &Plan { stamp, pages: pages.clone(), until });
            pages
        }
    };
    let shelves = pages.get(page).map_or(&[][..], Vec::as_slice);
    Ok(Response::json(&Page { shelves, more: page + 1 < pages.len() }))
}

/// Counts the titles shown, so those passed over many times give way.
fn seen(user: &str, request: &Request) -> Result<Response, String> {
    let ids: Vec<String> = request.json()?;
    let key = format!("shown:{user}");
    let mut shown: HashMap<String, u32> = load(&key);
    for id in ids.into_iter().filter(|id| is_id(id)).take(500) {
        *shown.entry(id).or_default() += 1;
    }
    store(&key, &shown);
    Ok(Response::text(204, ""))
}

#[derive(Serialize)]
struct Hidden {
    hidden: bool,
}

/// "Ne plus recommander": a hidden title leaves the shelves and counts against the ones like it.
fn hidden(user: &str, id: &str, toggle: bool) -> Response {
    let key = format!("hidden:{user}");
    let mut set: HashSet<String> = load(&key);
    if toggle {
        if !set.remove(id) {
            set.insert(id.to_owned());
        }
        store(&key, &set);
        host::delete(&format!("plan:{user}"));
    }
    Response::json(&Hidden { hidden: set.contains(id) })
}

struct Recommendations;

impl Extension for Recommendations {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/home") => home(&user, &request),
            ("POST", "/seen") => seen(&user, &request),
            (method, path) if path.starts_with("/hidden/") && is_id(&path[8..]) => Ok(hidden(&user, &path[8..], method == "POST")),
            _ => Ok(Response::text(404, "not found")),
        };
        answer.unwrap_or_else(|e| Response::text(502, &e))
    }

    fn on_event(event: Event) {
        if let (EventKind::PlaybackStop, Some(user)) = (event.kind, event.user) {
            host::delete(&format!("plan:{user}"));
        }
    }
}

larafin_sdk::export!(Recommendations);
