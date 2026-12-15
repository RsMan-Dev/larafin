//! MDBList lists as collections: each list the administrators add keeps a collection up to date with the library's
//! movies and series that the list holds, every 12 hours and after each scan.

mod api;
mod library;
mod matching;
mod source;
mod store;
mod sync;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host, serde_json};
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

fn is_admin(user: &str) -> Result<bool, String> {
    let account: serde_json::Value = host::api(&Request::get(&format!("/Users/{user}")))?.parse()?;
    Ok(account["Policy"]["IsAdministrator"].as_bool() == Some(true))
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
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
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
