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
use shelves::{Builder, Rng, Shelf, Title};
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

/// A plan's head, kept under `plan:<user>` (the one pages are served from) or `next:<user>` (the visit after).
/// Its shelves are kept one page per key, `page:<user>:<slot>:<n>`, so a page is read alone.
#[derive(Serialize, Deserialize)]
struct Head {
    stamp: String,
    /// Made while TMDB was paused: rebuilt once the pause ends (seconds since 1970), 0 for a full plan.
    #[serde(default)]
    until: u64,
    #[serde(default)]
    views: Vec<String>,
    pages: usize,
    slot: String,
}

impl Head {
    fn current(&self, stamp: &str) -> bool {
        self.stamp == stamp && (self.until == 0 || tmdb::now() < self.until)
    }
}

/// A plan as the older format kept it: all its pages in the one blob under `plan:<user>`, moved on first read.
#[derive(Deserialize)]
struct Legacy {
    stamp: String,
    pages: Vec<Vec<Shelf>>,
    #[serde(default)]
    until: u64,
    #[serde(default)]
    views: Vec<String>,
}

/// The titles `shown` keeps counts for, at most.
const SHOWN_MAX: usize = 2000;

#[derive(Serialize, Deserialize, Default)]
struct Want {
    views: Vec<String>,
    next: bool,
    /// The stamp of the request that asked: the plan is kept under it.
    #[serde(default)]
    stamp: String,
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

fn store<T: Serialize>(key: &str, value: &T) {
    host::set(key, &serde_json::to_vec(value).unwrap_or_default());
}

fn api<T: for<'de> Deserialize<'de>>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

/// A slot names one set of pages: unique, so a new plan never overwrites the pages of the one it replaces.
fn new_slot() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos())
}

fn page_key(user: &str, slot: &str, page: usize) -> String {
    format!("page:{user}:{slot}:{page}")
}

/// The head of the plan `name` (`plan` or `next`); a plan in the older format is moved to pages on the way.
fn read_head(name: &str, user: &str) -> Option<Head> {
    let key = format!("{name}:{user}");
    let bytes = host::get(&key)?;
    if let Ok(head) = serde_json::from_slice::<Head>(&bytes) {
        return Some(head);
    }
    let old: Legacy = serde_json::from_slice(&bytes).ok()?;
    let head = Head { stamp: old.stamp, until: old.until, views: old.views, pages: old.pages.len(), slot: new_slot() };
    for (n, page) in old.pages.iter().enumerate() {
        store(&page_key(user, &head.slot, n), page);
    }
    store(&key, &head);
    Some(head)
}

fn drop_pages(user: &str, head: &Head) {
    for page in 0..head.pages {
        host::delete(&page_key(user, &head.slot, page));
    }
}

/// Keeps a plan as `name`: its pages, then its head, then the pages of the plan it replaces are dropped.
fn keep(name: &str, user: &str, head: &Head, pages: &[Vec<Shelf>]) {
    let old = read_head(name, user);
    for (n, page) in pages.iter().enumerate() {
        store(&page_key(user, &head.slot, n), page);
    }
    store(&format!("{name}:{user}"), head);
    if let Some(old) = old {
        drop_pages(user, &old);
    }
}

/// Every shelf of the day, in order, cut into pages; `views` the libraries whose own shelves join the mix.
fn plan(user: &str, settings: &Settings, views: &[String]) -> Result<(Vec<Vec<Shelf>>, u64), String> {
    let day = today();
    let hidden: HashSet<String> = marks("hidden", user).into_iter().map(|(id, _)| id).collect();
    let mut shown: HashMap<String, u32> = host::get(&format!("shown:{user}")).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let listing: Listing = api(&format!("/Items?Recursive=true&IncludeItemTypes=Movie,Series&EnableImages=false&EnableUserData=true&Fields={FIELDS}&userId={user}"))?;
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
        let latest: Vec<Dto> = api(&format!("/Items/Latest?ParentId={view}&Limit=16&EnableImages=false&userId={user}")).unwrap_or_default();
        let picked: Vec<usize> = latest.iter().filter_map(|d| index.get(d.id.as_str()).copied()).collect();
        let score = if picked.is_empty() { 0.0 } else { builder.rank(&picked) };
        all.push(Shelf { key: format!("latest:{view}"), title: Title::Text(String::new()), items: Vec::new(), picked: Vec::new(), score });
    }
    Ok((shelves::pages(all, &items, settings.per_page as usize), tmdb.down.get()))
}

fn settings() -> Settings {
    larafin_sdk::settings().unwrap_or_else(|e| {
        host::log(larafin_sdk::LogLevel::Warn, &format!("settings unreadable, defaults used: {e}"));
        Settings::default()
    })
}

/// What the plan depends on beside the history counted by `fingerprint`.
fn stamp(views: &[String], fingerprint: &str) -> String {
    format!("{}|{}|{}|{fingerprint}", today(), host::settings(), views.join(","))
}

/// The stamp a plan of these views has now, kept for five minutes so a run of `/seen` counts the library once.
fn current_stamp(user: &str, views: &[String]) -> String {
    let key = format!("stamp:{user}:{}", views.join(","));
    host::cache_get(&key).unwrap_or_else(|| {
        let stamp = stamp(views, &fingerprint());
        host::cache_put(&key, &stamp, 300);
        stamp
    })
}

/// The plan of the views, stamped with the stamp of the request that asked for it (its user's view of the library).
fn build(user: &str, views: &[String], stamp: &str) -> Result<(Head, Vec<Vec<Shelf>>), String> {
    let (pages, until) = plan(user, &settings(), views)?;
    Ok((Head { stamp: stamp.to_owned(), until, views: views.to_vec(), pages: pages.len(), slot: new_slot() }, pages))
}

/// Asks the `plan` task for a plan: `next` ranges it under `next:` (the visit after), else under `plan:`.
fn ask(user: &str, views: &[String], next: bool, stamp: &str) {
    store(&format!("want:{user}"), &Want { views: views.to_vec(), next, stamp: stamp.to_owned() });
    if let Err(e) = host::start_task("plan") {
        host::log(larafin_sdk::LogLevel::Warn, &format!("plan task not started: {e}"));
    }
}

/// The kept `next` plan becomes the plan: the pointer moves first, then the old plan's pages go.
fn promote(user: &str, next: &Head) {
    let old = read_head("plan", user);
    store(&format!("plan:{user}"), next);
    host::delete(&format!("next:{user}"));
    if let Some(old) = old {
        drop_pages(user, &old);
    }
}

/// Serves the plan kept for the user, never computing on the way: when there is none, a task makes it and the
/// answer is 202. A newer one, made by `/seen` after the last visit, takes over at page 0, so the pages of one
/// visit come from one plan.
fn home(user: &str, request: &Request) -> Result<Response, String> {
    let page: usize = request.param("page").and_then(|p| p.parse().ok()).unwrap_or(0);
    let views: Vec<String> = request.param("views").unwrap_or_default().split(',').filter(|v| is_id(v)).map(str::to_owned).collect();
    let newer = if page == 0 { read_head("next", user).filter(|h| h.views == views) } else { None };
    let head = match newer {
        Some(next) => {
            promote(user, &next);
            next
        }
        None => match read_head("plan", user).filter(|h| h.views == views) {
            Some(head) => head,
            None => {
                ask(user, &views, false, &current_stamp(user, &views));
                return Ok(Response::text(202, ""));
            }
        },
    };
    let mut shelves: Vec<Shelf> = if page < head.pages {
        host::get(&page_key(user, &head.slot, page)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    } else {
        Vec::new()
    };
    // Titles hidden or played since the plan was made leave it now; the next plan leaves them out anyway.
    let gone: HashSet<String> = ["hidden", "played"].into_iter().flat_map(|kind| marks(kind, user)).map(|(id, _)| id).collect();
    shelves.iter_mut().for_each(|s| s.items.retain(|i| !gone.contains(i)));
    Ok(Response::json(&Page { shelves: &shelves, more: page + 1 < head.pages }))
}

/// Counts the titles shown, so those passed over many times give way; then, off the user's way, makes the
/// plan of the next visit when the history, the settings or the day changed.
fn seen(user: &str, request: &Request) -> Result<Response, String> {
    let ids: Vec<String> = request.json()?;
    let key = format!("shown:{user}");
    let mut shown: HashMap<String, u32> = host::get(&key).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for id in ids.into_iter().filter(|id| is_id(id)).take(500) {
        *shown.entry(id).or_default() += 1;
    }
    // shortcut: past SHOWN_MAX titles, the least shown are forgotten; the blob stays one read and one write.
    if shown.len() > SHOWN_MAX {
        let mut counts: Vec<(String, u32)> = shown.into_iter().collect();
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        counts.truncate(SHOWN_MAX);
        shown = counts.into_iter().collect();
    }
    store(&key, &shown);
    if let Some(kept) = read_head("next", user).or_else(|| read_head("plan", user)) {
        let stamp = current_stamp(user, &kept.views);
        if !kept.current(&stamp) {
            // shortcut: two pages seen within one rebuild both ask; harmless, the last one is kept.
            ask(user, &kept.views, true, &stamp);
        }
    }
    Ok(Response::text(204, ""))
}

/// The plans kept stop being current: the next `/seen` makes a new one. The pointer goes first, then the pages.
fn outdate(user: &str) {
    if let Some(mut plan) = read_head("plan", user) {
        plan.stamp.clear();
        store(&format!("plan:{user}"), &plan);
    }
    let next = read_head("next", user);
    host::delete(&format!("next:{user}"));
    if let Some(next) = next {
        drop_pages(user, &next);
    }
}

/// The ids under `kind:<user>:` with their values. A blob the older format kept under `kind:<user>` is moved to
/// keys of its own on the way.
fn marks(kind: &str, user: &str) -> Vec<(String, String)> {
    let base = format!("{kind}:{user}");
    let prefix = format!("{base}:");
    let mut out = Vec::new();
    for (key, value) in host::values(&base) {
        if key == base {
            for id in legacy(&value) {
                host::set(&format!("{prefix}{id}"), b"1");
                out.push((id, "1".to_owned()));
            }
            host::delete(&base);
        } else if let Some(id) = key.strip_prefix(&prefix) {
            out.push((id.to_owned(), String::from_utf8_lossy(&value).into_owned()));
        }
    }
    out
}

fn clear(kind: &str, user: &str) {
    for (id, _) in marks(kind, user) {
        host::delete(&format!("{kind}:{user}:{id}"));
    }
}

/// The ids of a hidden or played blob of the older format: a JSON array of ids.
fn legacy(value: &[u8]) -> Vec<String> {
    serde_json::from_slice::<Vec<String>>(value).unwrap_or_default()
}

#[derive(Serialize)]
struct Hidden {
    hidden: bool,
}

/// "Ne plus recommander": a hidden title leaves the shelves and counts against the ones like it.
fn hidden(user: &str, id: &str, toggle: bool) -> Response {
    let key = format!("hidden:{user}:{id}");
    let was = marks("hidden", user).iter().any(|(i, _)| i == id);
    let hidden = if toggle {
        if was {
            host::delete(&key);
        } else {
            host::set(&key, b"1");
        }
        outdate(user);
        !was
    } else {
        was
    };
    Response::json(&Hidden { hidden })
}

struct Recommendations;

impl Extension for Recommendations {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/home") => home(&user, &request),
            ("POST", "/seen") => seen(&user, &request),
            ("GET", "/hidden") => Ok(Response::json(&marks("hidden", &user).into_iter().map(|(id, _)| id).collect::<Vec<_>>())),
            (method, path) if path.starts_with("/hidden/") && is_id(&path[8..]) => Ok(hidden(&user, &path[8..], method == "POST")),
            _ => Ok(Response::text(404, "not found")),
        };
        answer.unwrap_or_else(|e| Response::text(502, &e))
    }

    fn on_event(event: Event) {
        if let (EventKind::PlaybackStop, Some(user)) = (event.kind, event.user) {
            // shortcut: an episode played leaves only itself, not its series, until the next plan.
            if let Some(item) = event.item {
                host::set(&format!("played:{user}:{item}"), b"1");
            }
            outdate(&user);
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "plan" => {
                // Up to five rounds, so the asks made while one round computes are taken by the next.
                for _ in 0..5 {
                    let wants = host::values("want:");
                    if wants.is_empty() {
                        break;
                    }
                    for (key, bytes) in wants {
                        let Some(user) = key.strip_prefix("want:") else { continue };
                        let want: Want = serde_json::from_slice(&bytes).unwrap_or_default();
                        host::delete(&key);
                        match build(user, &want.views, &want.stamp) {
                            Ok((head, pages)) if want.next => {
                                keep("next", user, &head, &pages);
                                clear("played", user);
                            }
                            Ok((head, pages)) => keep("plan", user, &head, &pages),
                            Err(e) => host::log(larafin_sdk::LogLevel::Warn, &format!("plan not made for {user}: {e}")),
                        }
                    }
                }
                Ok(())
            }
            "warm" => {
                warm(&settings());
                Ok(())
            }
            _ => Err(format!("no task `{name}`")),
        }
    }
}

/// Fills the day's TMDB lists of the popularity sources and of the popular shelves, so a plan waits for none.
fn warm(settings: &Settings) {
    let tmdb = Tmdb::new(&settings.tmdb_key, &settings.region, &settings.language, today() as i64);
    let mut names: Vec<String> = settings.popularity_sources.split([',', ' ']).filter(|s| !s.is_empty()).map(str::to_owned).collect();
    for line in shelves::lines(&settings.shelves).into_iter().filter(|l| l.kind == "popular") {
        names.extend(if line.args.is_empty() { vec!["trending".to_owned()] } else { line.args });
    }
    for name in &names {
        tmdb.ranked(&Source::parse(name));
    }
}

larafin_sdk::export!(Recommendations);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_in_the_older_format_is_read_as_pages() {
        let old = br#"{"stamp":"s","pages":[[{"key":"k","title":"t","items":["a"]}]],"until":0,"views":[]}"#;
        assert!(serde_json::from_slice::<Head>(old).is_err());
        let legacy: Legacy = serde_json::from_slice(old).unwrap();
        assert_eq!((legacy.stamp.as_str(), legacy.pages.len(), legacy.pages[0][0].items.len()), ("s", 1, 1));
    }

    #[test]
    fn hidden_and_played_of_the_older_format_are_ids() {
        assert_eq!(legacy(br#"["x","y"]"#), vec!["x".to_owned(), "y".to_owned()]);
        assert!(legacy(b"not json").is_empty());
    }

    #[test]
    fn a_head_is_current_for_its_stamp_until_its_pause_ends() {
        let head = |until| Head { stamp: "s".into(), until, views: Vec::new(), pages: 0, slot: "x".into() };
        assert!(head(0).current("s") && !head(0).current("t"));
        assert!(head(u64::MAX).current("s"));
        assert!(!head(1).current("s"));
    }
}
