//! Signs users in with an OpenID Connect provider: authorization code flow with PKCE, the account matched or
//! created in larafin by its name, its groups applied as rights. Served at `/web/login/oidc/...`.

mod flow;

use std::fmt::Display;
use std::time::{SystemTime, UNIX_EPOCH};

use flow::{authorize_url, base_url, form, identity, page, pkce_challenge, random, same_issuer, secure_url};
use larafin_sdk::{Extension, LogLevel, Request, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DISCOVERY_SECS: u64 = 3600;
const STATE_SECS: u64 = 600;
const STATE_KEYS: usize = 100;
const STATE_COOKIE: &str = "oidc_state";
const LOCAL_EXISTS: &str = "local account exists: an administrator must link it";

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    issuer: String,
    client_id: String,
    client_secret: String,
    scopes: String,
    username_claim: String,
    groups_claim: String,
    allowed_group: String,
    admin_group: String,
    create_users: bool,
    public_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            issuer: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            scopes: "openid profile email groups".into(),
            username_claim: "preferred_username".into(),
            groups_claim: "groups".into(),
            allowed_group: String::new(),
            admin_group: String::new(),
            create_users: true,
            public_url: String::new(),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Endpoints {
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
}

#[derive(Deserialize, Serialize)]
struct Cached {
    at: u64,
    endpoints: Endpoints,
}

#[derive(Deserialize)]
struct Pending {
    verifier: String,
    at: u64,
}

/// The discovery document: the issuer it declares, and the endpoints.
#[derive(Deserialize)]
struct Document {
    issuer: String,
    #[serde(flatten)]
    endpoints: Endpoints,
}

/// Where a sign-in goes: the account its subject is linked to, a new account, or a refusal.
#[derive(Debug, PartialEq)]
enum Link {
    Known(String),
    Create,
    Refuse(&'static str),
}

/// A step's failure: the page answered to the browser.
type Step<T> = Result<T, Response>;

struct OpenIdConnect;

impl Extension for OpenIdConnect {
    fn handle(request: Request) -> Response {
        login(&request).unwrap_or_else(|failure| failure)
    }
}

larafin_sdk::export!(OpenIdConnect);

fn login(request: &Request) -> Step<Response> {
    let settings = larafin_sdk::settings::<Settings>().map_err(|e| fail("reading the settings", e))?;
    match request.path.as_str() {
        "/start" => start(request, &settings),
        "/callback" => callback(request, &settings),
        _ => Err(page(404, "Unknown sign-in step.")),
    }
}

fn start(request: &Request, settings: &Settings) -> Step<Response> {
    let endpoints = discovery(&settings.issuer).map_err(|e| fail("reading the provider configuration", e))?;
    let pending = host::keys("state:")
        .into_iter()
        .map(|key| {
            let at = host::get(&key).and_then(|bytes| serde_json::from_slice::<Pending>(&bytes).ok()).map_or(0, |p| p.at);
            (at, key)
        })
        .collect();
    for key in evict(pending, now(), STATE_KEYS - 1) {
        host::delete(&key);
    }
    let state = random(16).map_err(|e| fail("starting the sign-in", e))?;
    let verifier = random(32).map_err(|e| fail("starting the sign-in", e))?;
    host::set(&format!("state:{state}"), json!({"verifier": verifier, "at": now()}).to_string().as_bytes());
    let url = authorize_url(
        &endpoints.authorization_endpoint,
        &settings.client_id,
        &redirect_uri(request, settings),
        &settings.scopes,
        &state,
        &pkce_challenge(&verifier),
    );
    // binds the sign-in to this browser: a callback link made in another one is refused
    let secure = if redirect_uri(request, settings).starts_with("https:") { "; Secure" } else { "" };
    let cookie = format!("{STATE_COOKIE}={state}; Path=/web/login/oidc; HttpOnly; SameSite=Lax; Max-Age={STATE_SECS}{secure}");
    let mut response = redirect(&url);
    response.headers.push(("set-cookie".into(), cookie));
    Ok(response)
}

/// The value of one of the extension's own cookies, the only ones larafin passes on.
fn cookie(request: &Request, name: &str) -> Option<String> {
    let header = request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("cookie"))?;
    header.1.split(';').filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v.to_owned())
}

fn callback(request: &Request, settings: &Settings) -> Step<Response> {
    if request.param("error").is_some() {
        return Err(page(400, "The identity provider refused the sign-in."));
    }
    let (Some(code), Some(state)) = (request.param("code"), request.param("state")) else {
        return Err(page(400, "The sign-in answer is incomplete."));
    };
    if cookie(request, STATE_COOKIE).as_deref() != Some(state.as_str()) {
        return Err(page(400, "The sign-in was started in another browser. Start again."));
    }
    let key = format!("state:{state}");
    let pending = host::get(&key).and_then(|bytes| serde_json::from_slice::<Pending>(&bytes).ok());
    host::delete(&key);
    let pending = pending
        .filter(|p| now().saturating_sub(p.at) < STATE_SECS)
        .ok_or_else(|| page(400, "The sign-in expired or was already used. Start again."))?;

    let endpoints = discovery(&settings.issuer).map_err(|e| fail("reading the provider configuration", e))?;
    let callback = redirect_uri(request, settings);
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", callback.as_str()),
        ("code_verifier", pending.verifier.as_str()),
        ("client_id", settings.client_id.as_str()),
    ];
    if !settings.client_secret.is_empty() {
        pairs.push(("client_secret", settings.client_secret.as_str()));
    }
    let token = Request { method: "POST".into(), body: form(&pairs).into_bytes(), ..Request::get(&endpoints.token_endpoint) }
        .with_header("content-type", "application/x-www-form-urlencoded");
    let tokens: Value = answer(host::fetch(&token)).map_err(|e| fail("exchanging the code", e))?;
    let access = field(&tokens, "access_token").map_err(|e| fail("exchanging the code", e))?;
    let userinfo = Request::get(&endpoints.userinfo_endpoint).with_header("authorization", &format!("Bearer {access}"));
    let info: Value = answer(host::fetch(&userinfo)).map_err(|e| fail("reading the user", e))?;

    let (name, groups) = identity(&info, &settings.username_claim, &settings.groups_claim);
    let name = name.ok_or_else(|| fail("reading the user", "no user name in the claims"))?;
    if !settings.allowed_group.is_empty() && !groups.contains(&settings.allowed_group) {
        return Err(page(403, "Your account is not allowed to sign in here."));
    }
    let subject = field(&info, "sub").map_err(|e| fail("reading the user", e))?;
    // an account answers to the provider identity it was linked to, never to whoever takes its name
    let key = format!("sub:{subject}");
    let known = host::get(&key).and_then(|b| String::from_utf8(b).ok()).or_else(|| migrate(&subject, &key));
    let same_name = find_account(&name)?.is_some();
    let id = match link(known, same_name, settings.create_users) {
        Link::Known(id) => id,
        Link::Create => {
            let id = create_account(&name)?;
            host::set(&key, id.as_bytes());
            host::set(&format!("created:{id}"), b"1");
            id
        }
        Link::Refuse(message) => return Err(page(403, message)),
    };
    // only the accounts this extension created take their administrator right from the provider
    if !settings.admin_group.is_empty() && host::get(&format!("created:{id}")).is_some() {
        set_admin(&id, groups.contains(&settings.admin_group)).map_err(|e| fail("updating the rights", e))?;
    }
    host::sign_in(&id).map_err(|e| fail("signing in", e))?;
    Ok(redirect("/web"))
}

/// Where a sign-in goes: the account its subject is linked to, else a new one when creating is allowed.
/// An existing account of the same name is never taken over: an administrator links it.
fn link(known: Option<String>, same_name: bool, create: bool) -> Link {
    match (known, same_name, create) {
        (Some(id), _, _) => Link::Known(id),
        (None, true, _) => Link::Refuse(LOCAL_EXISTS),
        (None, false, true) => Link::Create,
        (None, false, false) => Link::Refuse("No account matches your user name, and creating accounts is off."),
    }
}

/// The pending sign-ins to delete, oldest first: the expired ones, then the oldest beyond `keep`.
fn evict(mut pending: Vec<(u64, String)>, now: u64, keep: usize) -> Vec<String> {
    pending.sort();
    let (expired, live): (Vec<_>, Vec<_>) = pending.into_iter().partition(|(at, _)| now.saturating_sub(*at) >= STATE_SECS);
    let surplus = live.len().saturating_sub(keep);
    expired.into_iter().chain(live.into_iter().take(surplus)).map(|(_, key)| key).collect()
}

/// Links a subject that an earlier version bound as `subject:{id}`: moves the link to `sub:{sub}` and returns its id.
/// The account is not marked as created here: the earlier version linked local accounts by name, so its rights stay local.
fn migrate(subject: &str, key: &str) -> Option<String> {
    let linked: Vec<(String, String)> = host::keys("subject:")
        .into_iter()
        .map(|k| {
            let value = host::get(&k).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
            (k, value)
        })
        .collect();
    let legacy = legacy_key(&linked, subject)?;
    let id = legacy.trim_start_matches("subject:").to_owned();
    host::set(key, id.as_bytes());
    host::delete(&legacy);
    Some(id)
}

/// The `subject:{id}` key whose value is `subject`, if any.
fn legacy_key(linked: &[(String, String)], subject: &str) -> Option<String> {
    linked.iter().find(|(_, value)| value == subject).map(|(key, _)| key.clone())
}

/// The endpoints of the issuer's discovery document, kept for an hour. The document must declare the issuer
/// it was asked for, and the endpoints must be https (or localhost).
fn discovery(issuer: &str) -> Result<Endpoints, String> {
    if issuer.is_empty() {
        return Err("no issuer set".into());
    }
    if !secure_url(issuer) {
        return Err("the issuer is not https".into());
    }
    let key = format!("discovery:{issuer}");
    let cached = host::get(&key).and_then(|bytes| serde_json::from_slice::<Cached>(&bytes).ok());
    if let Some(cached) = cached.filter(|c| now().saturating_sub(c.at) < DISCOVERY_SECS) {
        return Ok(cached.endpoints);
    }
    let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    let document: Document = answer(host::fetch(&Request::get(&url)))?;
    let e = &document.endpoints;
    if !same_issuer(issuer, &document.issuer) {
        return Err(format!("the document declares the issuer {}", document.issuer));
    }
    if ![&e.authorization_endpoint, &e.token_endpoint, &e.userinfo_endpoint].into_iter().all(|url| secure_url(url)) {
        return Err("an endpoint is not https".into());
    }
    host::set(&key, json!({"at": now(), "endpoints": document.endpoints}).to_string().as_bytes());
    Ok(document.endpoints)
}

/// The id of the account named `name` (without regard to case), if there is one.
fn find_account(name: &str) -> Step<Option<String>> {
    let users: Value = answer(host::api(&Request::get("/Users"))).map_err(|e| fail("finding the account", e))?;
    let found = users.as_array().and_then(|list| list.iter().find(|u| u["Name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))));
    found.map(|user| field(user, "Id").map_err(|e| fail("finding the account", e))).transpose()
}

/// A new account named `name`, with a random password.
fn create_account(name: &str) -> Step<String> {
    let password = random(32).map_err(|e| fail("creating the account", e))?;
    let created: Value = answer(host::api(&Request::post_json("/Users/New", &json!({"Name": name, "Password": password}))))
        .map_err(|e| fail("creating the account", e))?;
    field(&created, "Id").map_err(|e| fail("creating the account", e))
}

/// Sets the account's `IsAdministrator` to `admin`, sending its whole policy back when it changes.
fn set_admin(id: &str, admin: bool) -> Result<(), String> {
    let user: Value = answer(host::api(&Request::get(&format!("/Users/{id}"))))?;
    let mut policy = user["Policy"].clone();
    if policy["IsAdministrator"].as_bool() == Some(admin) {
        return Ok(());
    }
    policy["IsAdministrator"] = json!(admin);
    ok(host::api(&Request::post_json(&format!("/Users/{id}/Policy"), &policy))).map(|_| ())
}

fn redirect_uri(request: &Request, settings: &Settings) -> String {
    let header = |name: &str| request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    let proto = header("x-forwarded-proto").unwrap_or("http");
    let authority = header("x-forwarded-host").or(header("host")).unwrap_or_default();
    format!("{}/web/login/oidc/callback", base_url(&settings.public_url, proto, authority))
}

fn redirect(location: &str) -> Response {
    Response { status: 302, headers: vec![("location".into(), location.into())], body: Vec::new() }
}

/// Logs the step's error, which may hold provider details, and answers with a page that does not.
fn fail(step: &str, error: impl Display) -> Response {
    host::log(LogLevel::Warn, &format!("oidc: {step}: {error}"));
    page(502, &format!("The sign-in failed while {step}."))
}

fn ok(result: Result<Response, String>) -> Result<Response, String> {
    let response = result?;
    if (200..300).contains(&response.status) { Ok(response) } else { Err(format!("HTTP {}", response.status)) }
}

fn answer<T: serde::de::DeserializeOwned>(result: Result<Response, String>) -> Result<T, String> {
    serde_json::from_slice(&ok(result)?.body).map_err(|e| e.to_string())
}

fn field(value: &Value, key: &str) -> Result<String, String> {
    value[key].as_str().map(str::to_owned).ok_or_else(|| format!("no {key} in the answer"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_linked_by_the_earlier_version_is_found() {
        let linked = vec![("subject:7".to_string(), "sub-a".to_string()), ("subject:9".to_string(), "sub-b".to_string())];
        assert_eq!(legacy_key(&linked, "sub-b"), Some("subject:9".to_string()));
        assert_eq!(legacy_key(&linked, "sub-c"), None);
    }

    #[test]
    fn a_local_account_is_linked_by_an_administrator_only() {
        assert_eq!(link(None, true, true), Link::Refuse(LOCAL_EXISTS));
        assert_eq!(link(Some("u1".into()), true, false), Link::Known("u1".into()));
        assert_eq!(link(None, false, true), Link::Create);
        assert_eq!(link(None, false, false), Link::Refuse("No account matches your user name, and creating accounts is off."));
    }

    #[test]
    fn the_oldest_pending_sign_ins_go_first() {
        let pending = vec![(990, "state:b".to_string()), (100, "state:old".into()), (995, "state:c".into()), (0, "state:dead".into())];
        assert_eq!(evict(pending.clone(), 1000, 3), vec!["state:dead".to_string(), "state:old".into()]);
        assert_eq!(evict(pending, 1000, 1), vec!["state:dead".to_string(), "state:old".into(), "state:b".into()]);
    }
}
