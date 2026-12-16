//! MDBList lists as collections: each list the administrators add keeps a collection up to date with the library's
//! movies and series that the list holds, every 12 hours and after each scan.

mod api;
mod library;
mod matching;
mod source;
mod store;
mod sync;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use serde::{Deserialize, Serialize};

use source::Source;
use store::List;

/// A stored list, with the error of its last sync, if it failed.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    list: List,
    error: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Input {
    id: String,
    source: String,
    name: String,
}

/// Whether the request's signed-in user is an administrator, as larafin knows it without a read.
fn is_admin() -> bool {
    host::authenticated_user().is_some_and(|account| account.is_admin)
}

/// Adds the list, or changes the one whose id is given; its collection stays.
fn save(request: &Request) -> Response {
    let input: Input = match request.json() {
        Ok(input) => input,
        Err(e) => return Response::text(400, &e),
    };
    let Some(source) = Source::parse(&input.source) else {
        return Response::text(400, "the source is a MDBList URL, user/list or a numeric list id");
    };
    let name = match input.name.trim() {
        "" => source.default_name(),
        name => name.into(),
    };
    let list = if input.id.is_empty() {
        List { id: store::new_id(), source: input.source.trim().into(), name, collection_id: None }
    } else {
        let Some(old) = store::list(&input.id) else { return Response::text(404, "no such list") };
        List { source: input.source.trim().into(), name, ..old }
    };
    store::save(&list);
    Response::json(&list)
}

struct MdbList;

impl Extension for MdbList {
    fn handle(request: Request) -> Response {
        if request.user.is_none() {
            return Response::text(401, "sign in first");
        }
        if !is_admin() {
            return Response::text(403, "administrators only");
        }
        let path: Vec<&str> = request.path.trim_matches('/').split('/').collect();
        match (request.method.as_str(), path.as_slice()) {
            ("GET", ["lists"]) => Response::json(&store::all().into_iter().map(|list| Listed { error: store::error(&list.id), list }).collect::<Vec<_>>()),
            ("POST", ["lists"]) => save(&request),
            ("DELETE", ["lists", id]) => {
                if store::list(id).is_none() {
                    return Response::text(404, "no such list");
                }
                store::delete(id);
                Response::text(204, "")
            }
            ("POST", ["sync"]) => {
                // The button asks MDBList again; only the scheduled sync may reuse the cached items.
                for list in store::all() {
                    if let Some(source) = Source::parse(&list.source) {
                        api::forget(&source);
                    }
                }
                match host::start_task("sync") {
                    Ok(()) => Response::text(202, ""),
                    Err(e) => Response::text(502, &e),
                }
            }
            _ => Response::text(404, "not found"),
        }
    }

    fn on_event(event: Event) {
        if let EventKind::LibraryScanned = event.kind {
            if let Err(e) = host::start_task("sync") {
                host::log(LogLevel::Warn, &format!("mdblist: {e}"));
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

larafin_sdk::export!(MdbList);
