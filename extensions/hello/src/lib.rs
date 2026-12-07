//! Answers `/extensions/hello/api/echo`, counts its calls in its store, and reports a fixed intro.

use larafin_sdk::{Extension, Request, Response, Segment, SegmentKind, host};

struct Hello;

#[derive(serde::Serialize)]
struct Echo {
    user: Option<String>,
    name: Option<String>,
    calls: u64,
    settings: String,
}

impl Extension for Hello {
    fn handle(request: Request) -> Response {
        match request.path.as_str() {
            "/echo" => {
                let count = host::get("calls").and_then(|b| String::from_utf8(b).ok()?.parse::<u64>().ok()).unwrap_or(0) + 1;
                host::set("calls", count.to_string().as_bytes());
                Response::json(&Echo { user: request.user.clone(), name: request.param("name"), calls: count, settings: host::settings() })
            }
            "/me" => match host::api(&Request::get("/Users/Me")) {
                Ok(answer) => Response::new(answer.status, "application/json", answer.body),
                Err(e) => Response::text(502, &e),
            },
            "/spin" => loop {
                std::hint::black_box(0);
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn detect_segments(_item: String) -> Result<Vec<Segment>, String> {
        Ok(vec![Segment { kind: SegmentKind::Intro, start_seconds: 1.0, end_seconds: 2.5 }])
    }
}

larafin_sdk::export!(Hello);
