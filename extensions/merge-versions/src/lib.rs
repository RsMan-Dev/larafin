//! Merges the files of one movie or episode into one item with several versions, as Jellyfin's Merge Versions does,
//! and splits them back. Once a day, and after each scan when `auto` is on; the page's button always merges.

mod catalog;
mod plan;

use larafin_sdk::serde_json::Value;
use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host, settings};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) libraries: String,
    pub(crate) episodes: bool,
    pub(crate) auto: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { libraries: String::new(), episodes: true, auto: false }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview<'a> {
    key: &'a str,
    items: Vec<Entry<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Entry<'a> {
    id: &'a str,
    name: &'a str,
    path: Option<&'a str>,
    library: &'a str,
    production_year: Option<i64>,
    series_name: Option<&'a str>,
    parent_index_number: Option<i64>,
    index_number: Option<i64>,
}

fn is_admin(user: &str) -> Result<bool, String> {
    Ok(catalog::get::<Value>(&format!("/Users/{user}"))?["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

/// Merges every group; a failing one is logged and the others still go.
fn merge_all(s: &Settings) -> Result<(), String> {
    let groups = catalog::groups(s)?;
    for (i, group) in groups.iter().enumerate() {
        host::progress(i as f64 * 100.0 / groups.len() as f64);
        if let Err(e) = catalog::merge(group) {
            host::log(LogLevel::Warn, &format!("merge-versions: {}: {e}", group.key));
        }
    }
    host::progress(100.0);
    Ok(())
}

/// The scheduled and scan runs merge only with `auto`; a press of the button sets the flag that lets it through.
fn merge_task() -> Result<(), String> {
    let s: Settings = settings()?;
    let pressed = host::get("pressed").is_some();
    host::delete("pressed");
    if pressed || s.auto { merge_all(&s) } else { Ok(()) }
}

fn preview() -> Result<Response, String> {
    let groups = catalog::groups(&settings()?)?;
    let view: Vec<Preview> = groups
        .iter()
        .map(|g| Preview {
            key: &g.key,
            items: g
                .items
                .iter()
                .map(|i| Entry {
                    id: &i.id,
                    name: &i.name,
                    path: i.path.as_deref(),
                    library: &i.library,
                    production_year: i.production_year,
                    series_name: i.series_name.as_deref(),
                    parent_index_number: i.parent_index_number,
                    index_number: i.index_number,
                })
                .collect(),
        })
        .collect();
    Ok(Response::json(&view))
}

fn press() -> Result<Response, String> {
    host::set("pressed", b"1");
    if let Err(e) = host::start_task("merge") {
        host::delete("pressed");
        return Err(e);
    }
    Ok(Response::text(202, "merging"))
}

fn split_all() -> Result<Response, String> {
    Ok(Response::json(&catalog::split_all(&settings()?)?))
}

struct MergeVersions;

impl Extension for MergeVersions {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
        }
        let result = match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/preview") => preview(),
            ("POST", "/merge") => press(),
            ("POST", "/split-all") => split_all(),
            _ => return Response::text(404, "not found"),
        };
        result.unwrap_or_else(|e| Response::text(500, &e))
    }

    fn on_event(event: Event) {
        if !matches!(event.kind, EventKind::LibraryScanned) {
            return;
        }
        match settings::<Settings>() {
            Ok(s) if s.auto => {
                if let Err(e) = host::start_task("merge") {
                    host::log(LogLevel::Warn, &format!("merge-versions: {e}"));
                }
            }
            Ok(_) => {}
            Err(e) => host::log(LogLevel::Warn, &format!("merge-versions: {e}")),
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "merge" => merge_task(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(MergeVersions);
