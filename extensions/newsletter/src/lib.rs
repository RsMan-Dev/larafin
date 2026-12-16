//! Mails a digest of what the library added since the last one: movies, episodes and albums, daily or weekly.

mod jellyfin;
mod mail;
mod plan;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, Mail, Request, Response, host, settings, t};
use plan::Digest;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    recipients: String,
    frequency: String,
    weekday: String,
    public_url: String,
    include_movies: bool,
    include_series: bool,
    include_music: bool,
    subject_prefix: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recipients: String::new(),
            frequency: "weekly".into(),
            weekday: "monday".into(),
            public_url: String::new(),
            include_movies: true,
            include_series: true,
            include_music: true,
            subject_prefix: String::new(),
        }
    }
}

const LAST_SENT: &str = "last_sent";

fn clock() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn last_sent() -> Option<u64> {
    host::get(LAST_SENT).and_then(|bytes| String::from_utf8(bytes).ok()?.parse().ok())
}

/// What was added since the last newsletter (or the last period, the first time).
fn collect(s: &Settings, now: u64) -> Result<Digest, String> {
    let since = plan::since(&s.frequency, last_sent(), now);
    let types: Vec<&str> = [(s.include_movies, "Movie"), (s.include_series, "Episode"), (s.include_music, "MusicAlbum")]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, kind)| kind)
        .collect();
    Ok(plan::digest(&jellyfin::added(&types, since)?))
}

/// Mails the digest when due, or at once when `force`, then remembers the time; the time moves only after a mail
/// went out. Returns the number of items mailed, `None` when nothing was due.
fn run(force: bool) -> Result<Option<usize>, String> {
    let s: Settings = settings()?;
    let now = clock();
    if !force && !plan::due(&s.frequency, &s.weekday, last_sent(), now) {
        return Ok(None);
    }
    let digest = collect(&s, now)?;
    if !digest.is_empty() {
        let to = plan::recipients(&s.recipients);
        if to.is_empty() {
            return Err("no recipients in the settings".into());
        }
        let base = mail::base(&s.public_url);
        let subject = mail::subject(&s.subject_prefix, &digest, &t);
        deliver(&to, &subject, &mail::html(&digest, base, &t), &mail::text(&digest, base, &t))?;
    }
    host::set(LAST_SENT, now.to_string().as_bytes());
    Ok(Some(digest.len()))
}

/// The one call that sends mail, through the host's `send-mail` function.
fn deliver(to: &[String], subject: &str, html: &str, text: &str) -> Result<(), String> {
    host::send_mail(&Mail { to: to.to_vec(), subject: subject.into(), html: html.into(), text: text.into() })
}

/// Whether the signed-in user is an administrator, as the playback statistics check it.
fn is_admin(user: &str) -> Result<bool, String> {
    let account: serde_json::Value = host::api(&Request::get(&format!("/Users/{user}")))?.parse()?;
    Ok(account["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

fn preview() -> Result<String, String> {
    let s: Settings = settings()?;
    let digest = collect(&s, clock())?;
    Ok(mail::html(&digest, mail::base(&s.public_url), &t))
}

struct Newsletter;

impl Extension for Newsletter {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(502, &e),
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/preview") => match preview() {
                Ok(html) => Response::new(200, "text/html; charset=utf-8", html.into_bytes()),
                Err(e) => Response::text(502, &e),
            },
            ("POST", "/send-now") => match run(true) {
                Ok(sent) => Response::text(200, &format!("{} new items mailed", sent.unwrap_or(0))),
                Err(e) => Response::text(502, &e),
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "send" => run(false).map(|_| ()),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Newsletter);
