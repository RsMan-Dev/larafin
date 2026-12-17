//! Answers `/extensions/hello/api/echo`, counts its calls in its store, reports a fixed intro, offers one subtitle, can refuse playback, checks passwords, signs a browser in, sends a mail, translates and streams a body.

use larafin_sdk::{Extension, Mail, PlaybackDecision, Request, Response, Segment, SegmentKind, SubtitleFile, SubtitleInfo, host};

struct Hello;

#[derive(serde::Deserialize)]
struct Me {
    #[serde(rename = "Name")]
    name: String,
}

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
            // the cache: answers what the last call left, `none` at first
            "/cached" => {
                let last = host::cache_get("seen").unwrap_or_else(|| "none".into());
                host::cache_put("seen", "yes", 60);
                Response::text(200, &last)
            }
            "/tools" => {
                let owner = host::lock("l", 10);
                let text = format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    host::authenticated_user().is_some_and(|u| u.is_admin),
                    host::increment("n", 2),
                    host::cache_add("a", "1", 60),
                    host::cache_add("a", "2", 60),
                    owner.is_some(),
                    host::lock("l", 10).is_some(),
                    host::throttle("t", 1, 60).is_none(),
                    host::throttle("t", 1, 60).is_some(),
                    host::values("n").len(),
                    host::wait_turn("w", 1, 60, 5),
                    host::wait_turn("w", 1, 60, 5),
                    host::wait_turn("s", 1, 1, 3) && host::wait_turn("s", 1, 1, 3),
                );
                if let Some(owner) = owner {
                    host::unlock("l", &owner);
                }
                Response::text(200, &text)
            }
            "/user" => match host::authenticated_user() {
                Some(me) => Response::text(200, &format!("{}|{}", me.name, host::user(&me.id).map(|u| u.name).unwrap_or_default())),
                None => Response::text(404, "no user"),
            },
            "/me" => match host::api(&Request::get("/Users/Me")) {
                Ok(answer) => Response::new(answer.status, "application/json", answer.body),
                Err(e) => Response::text(502, &e),
            },
            "/binary" => match host::api(&Request::get("/Users/Me").accept_msgpack()).and_then(|answer| answer.msgpack::<Me>()) {
                Ok(me) => Response::text(200, &me.name),
                Err(e) => Response::text(500, &e),
            },
            // `mail`: sends to `?to=`, else a fixed test address
            "/mail" => {
                let to = request.param("to").unwrap_or_else(|| "test@example.com".into());
                match host::send_mail(&Mail { to: vec![to], subject: "Hello".into(), html: "<p>Hi</p>".into(), text: "Hi".into() }) {
                    Ok(()) => Response::text(200, "sent"),
                    Err(e) => Response::text(400, &e),
                }
            }
            // `login`: signs the browser in as `?user=`
            "/start" => match host::sign_in(&request.param("user").unwrap_or_default()) {
                Ok(()) => Response { status: 302, headers: vec![("location".into(), "/web".into())], body: Vec::new() },
                Err(e) => Response::text(400, &e),
            },
            // `translate`: `?name=` fills `{name}` in the request's language; an absent key is answered as itself
            "/translate" => {
                let name = request.param("name").unwrap_or_default();
                Response::text(200, &format!("{}|{}", larafin_sdk::t("greeting", &[("name", name.as_str())]), larafin_sdk::t("absent", &[])))
            }
            // a mount: answers the path it was sent to
            path if path.to_ascii_lowercase().starts_with("hello_mount/") => Response::text(200, path),
            // `stream`: three chunks, sent as they are written; `stream/many`: 64 KiB, stopped once the client is gone
            "/stream" => Response::stream("text/plain; charset=utf-8", |w| {
                for part in ["one\n", "two\n", "three\n"] {
                    if w.write(part.as_bytes()).is_err() {
                        return;
                    }
                }
            }),
            "/stream/many" => Response::stream("text/plain; charset=utf-8", |w| {
                for _ in 0..64 {
                    if w.write(&[b'x'; 1024]).is_err() {
                        host::set("cut", b"yes");
                        return;
                    }
                }
            }),
            // `stream/paced`: eight chunks, a tenth of a second apart; `stream/stall`: one chunk, then nothing
            "/stream/paced" => Response::stream("text/plain; charset=utf-8", |w| {
                for i in 0..8 {
                    let started = std::time::Instant::now();
                    while started.elapsed() < std::time::Duration::from_millis(100) {
                        std::hint::black_box(0);
                    }
                    if w.write(format!("tick {i}\n").as_bytes()).is_err() {
                        return;
                    }
                }
            }),
            "/stream/stall" => Response::stream("text/plain; charset=utf-8", |w| {
                let _ = w.write(b"first\n");
                loop {
                    std::hint::black_box(0);
                }
            }),
            "/spin" => loop {
                std::hint::black_box(0);
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn detect_segments(_item: String) -> Result<Vec<Segment>, String> {
        Ok(vec![Segment { kind: SegmentKind::Intro, start_seconds: 1.0, end_seconds: 2.5 }])
    }

    fn search_subtitles(_item: String, language: String) -> Result<Vec<SubtitleInfo>, String> {
        Ok(vec![SubtitleInfo { id: format!("s1:{language}"), name: "Heat.srt".into(), language, format: "srt".into(), hearing_impaired: false }])
    }

    fn fetch_subtitle(id: String) -> Result<SubtitleFile, String> {
        let language = id.strip_prefix("s1:").ok_or("no such subtitle")?.to_owned();
        Ok(SubtitleFile { format: "srt".into(), language, data: b"1\n00:00:01,000 --> 00:00:02,000\nHi\n".to_vec() })
    }

    // `auth`: a directory that knows two passwords and leaves every other to larafin.
    fn check_password(_name: String, password: String) -> Result<Option<bool>, String> {
        Ok(match password.as_str() {
            "directory-yes" => Some(true),
            "directory-no" => Some(false),
            _ => None,
        })
    }

    fn find_lyrics(_item: String) -> Result<Option<String>, String> {
        Ok(Some("[00:01.00]hello".into()))
    }

    fn item_metadata(_item: String) -> Result<Option<String>, String> {
        Ok(Some(r#"{"Tags":["from-hello"],"CriticRating":87}"#.into()))
    }

    // Refuses playback while the greeting setting is `stop`.
    fn playback_start(_item: String, _user: String, _device: Option<String>) -> PlaybackDecision {
        if host::settings().contains(r#""greeting":"stop""#) { PlaybackDecision::Deny("hello says stop".into()) } else { PlaybackDecision::Allow }
    }
}

larafin_sdk::export!(Hello);
