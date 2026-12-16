//! The user's link to Last.fm: signed in through Last.fm's page, the session key kept under the user, and the options.

use larafin_sdk::{LogLevel, Request, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::{self, Failure, Settings};

#[derive(Serialize, Deserialize, Clone)]
pub struct Link {
    pub name: String,
    pub key: String,
    #[serde(default)]
    pub import_loved: bool,
}

#[derive(Deserialize)]
pub struct Options {
    import_loved: bool,
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

fn pending(user: &str) -> String {
    format!("pending:{user}")
}

pub fn link(user: &str) -> Option<Link> {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok())
}

fn save(user: &str, link: &Link) {
    host::set(&key(user), &serde_json::to_vec(link).unwrap_or_default());
}

/// The users who linked an account, by id.
pub fn users() -> Vec<String> {
    host::keys("user:").into_iter().filter_map(|k| k.strip_prefix("user:").map(str::to_owned)).collect()
}

/// The address larafin answers at, as the browser reaches it: the proxy's headers, else the request's host.
fn base(request: &Request) -> String {
    let header = |name: &str| request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    let proto = header("x-forwarded-proto").unwrap_or("http");
    let authority = header("x-forwarded-host").or(header("host")).unwrap_or_default();
    format!("{proto}://{authority}")
}

/// The return address of a sign-in: the extension's web page, which posts the state and token back.
fn callback_url(base: &str, state: &str) -> String {
    format!("{base}/web/extensions/lastfm/callback?state={state}")
}

/// The Last.fm page to open; its return address carries a random state that only this user's pending link holds.
pub fn start(settings: &Settings, user: &str, request: &Request) -> Result<Response, String> {
    let state = random(16)?;
    host::set(&pending(user), state.as_bytes());
    Ok(Response::json(&json!({ "url": api::sign_in_url(settings, &callback_url(&base(request), &state)) })))
}

#[derive(Deserialize)]
pub struct Callback {
    state: String,
    token: String,
}

/// The web page's return: the token becomes the session key. A state that is not this user's pending one is refused.
pub fn callback(settings: &Settings, user: &str, answer: Callback) -> Response {
    let expected = host::get(&pending(user)).unwrap_or_default();
    if expected.is_empty() || answer.state.as_bytes() != expected.as_slice() {
        return Response::text(403, "this sign-in was not asked for");
    }
    host::delete(&pending(user));
    match session(settings, &answer.token) {
        Ok((name, key)) => {
            let import_loved = link(user).is_some_and(|l| l.import_loved);
            save(user, &Link { name: name.clone(), key, import_loved });
            Response::json(&json!({ "linked": true, "name": name }))
        }
        Err(failure) => {
            host::log(LogLevel::Warn, &format!("lastfm session: {failure}"));
            let status = match failure {
                Failure::Key(_) => 400,
                Failure::Unreachable(_) => 502,
                _ => 403,
            };
            Response::text(status, "Last.fm sign-in failed")
        }
    }
}

/// The name and session key of the account that approved `token`.
fn session(settings: &Settings, token: &str) -> Result<(String, String), Failure> {
    let answer = api::call(settings, "auth.getSession", vec![("token".into(), token.into())], None)?;
    let text = |field: &str| answer["session"][field].as_str().map(str::to_owned);
    match (text("name"), text("key")) {
        (Some(name), Some(key)) => Ok((name, key)),
        _ => Err(Failure::Refused("Last.fm sent no session".into())),
    }
}

/// Forgets the account here; the queue and the playing track go with it, since they belong to that account.
pub fn unlink(user: &str) -> Response {
    forget(user);
    Response::json(&json!({ "linked": false }))
}

fn forget(user: &str) {
    host::delete(&key(user));
    host::delete(&pending(user));
    crate::queue::forget(user);
    crate::scrobble::forget_playing(user);
}

/// A session Last.fm no longer takes (code 9) unlinks the account, as ListenBrainz's does; the failure is logged, never with the key.
pub fn failed(user: &str, what: &str, failure: Failure) -> String {
    if let Failure::Revoked(_) = failure {
        forget(user);
        host::log(LogLevel::Warn, &format!("{what}: session revoked, account of {user} unlinked"));
    }
    failure.to_string()
}

pub fn status(user: &str) -> Response {
    let link = link(user);
    let import_loved = link.as_ref().is_some_and(|l| l.import_loved);
    Response::json(&json!({ "linked": link.is_some(), "name": link.map(|l| l.name), "import_loved": import_loved }))
}

pub fn options(user: &str, options: Options) -> Response {
    match link(user) {
        Some(mut link) => {
            link.import_loved = options.import_loved;
            save(user, &link);
            Response::json(&json!({ "import_loved": options.import_loved }))
        }
        None => Response::text(409, "not linked"),
    }
}

/// `len` random bytes as hexadecimal: the state of a sign-in.
fn random(len: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_return_address_is_the_web_page_with_the_state() {
        assert_eq!(super::callback_url("https://l.example", "ab12"), "https://l.example/web/extensions/lastfm/callback?state=ab12");
    }
}
