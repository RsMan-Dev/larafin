//! Automatic collections: each administrator's rule keeps a collection up to date with the movies and series that match it.

mod library;
mod rules;
mod store;
mod sync;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, cached_json, host};

use rules::Rule;
use serde::Serialize;

/// A stored rule, with the reason it cannot run now, if it cannot.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    rule: Rule,
    error: Option<String>,
}

/// Whether the request's signed-in user is an administrator, as larafin knows it without a read.
fn is_admin() -> bool {
    host::authenticated_user().is_some_and(|account| account.is_admin)
}

/// Creates the rule, or replaces it when its id is given.
fn save(request: &Request) -> Response {
    let mut rule: Rule = match request.json() {
        Ok(rule) => rule,
        Err(e) => return Response::text(400, &e),
    };
    if let Err(e) = rule.check() {
        return Response::text(400, &e);
    }
    if rule.id.is_empty() {
        rule.id = store::new_id();
    } else if store::rule(&rule.id).is_none() {
        return Response::text(404, "no such rule");
    }
    store::save(&rule);
    Response::json(&rule)
}

/// Seconds a preview is kept: it reads the whole library, and a change of the rule forgets it.
const PREVIEW_TTL: u32 = 60;

fn preview(id: &str) -> Response {
    let Some(rule) = store::rule(id) else { return Response::text(404, "no such rule") };
    match cached_json(&format!("preview:{id}"), PREVIEW_TTL, || sync::preview(&rule)) {
        Ok(preview) => Response::json(&preview),
        Err(e) => Response::text(422, &e),
    }
}

struct AutoCollections;

impl Extension for AutoCollections {
    fn handle(request: Request) -> Response {
        if request.user.is_none() {
            return Response::text(401, "sign in first");
        }
        if !is_admin() {
            return Response::text(403, "administrators only");
        }
        let path: Vec<&str> = request.path.trim_matches('/').split('/').collect();
        match (request.method.as_str(), path.as_slice()) {
            ("GET", ["rules"]) => Response::json(&store::all().into_iter().map(|rule| Listed { error: rule.problem(), rule }).collect::<Vec<_>>()),
            ("POST", ["rules"]) => save(&request),
            ("DELETE", ["rules", id]) => {
                if store::rule(id).is_none() {
                    return Response::text(404, "no such rule");
                }
                store::delete(id);
                Response::text(204, "")
            }
            ("GET", ["rules", id, "preview"]) => preview(id),
            ("POST", ["sync"]) => match host::start_task("sync") {
                Ok(()) => Response::text(202, ""),
                Err(e) => Response::text(502, &e),
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn on_event(event: Event) {
        if let EventKind::LibraryScanned = event.kind {
            if let Err(e) = host::start_task("sync") {
                host::log(LogLevel::Warn, &format!("auto-collections: {e}"));
            }
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "sync" => sync::all(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(AutoCollections);
