//! Automatic collections: each administrator's rule keeps a collection up to date with the movies and series that match it.

mod library;
mod rules;
mod store;
mod sync;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host, serde_json};

use rules::Rule;
use serde::Serialize;

/// A stored rule, with the reason it cannot run now, if it cannot.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    rule: Rule,
    error: Option<String>,
}

fn is_admin(user: &str) -> Result<bool, String> {
    let account: serde_json::Value = host::api(&Request::get(&format!("/Users/{user}")))?.parse()?;
    Ok(account["Policy"]["IsAdministrator"].as_bool() == Some(true))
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

fn preview(id: &str) -> Response {
    let Some(rule) = store::rule(id) else { return Response::text(404, "no such rule") };
    match sync::preview(&rule) {
        Ok(preview) => Response::json(&preview),
        Err(e) => Response::text(422, &e),
    }
}

struct AutoCollections;

impl Extension for AutoCollections {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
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
            ("POST", ["sync"]) => match sync::all() {
                Ok(()) => Response::text(204, ""),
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
