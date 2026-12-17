//! Signs users in with an OpenID Connect provider: authorization code flow with PKCE, the account matched or
//! created in larafin by its name, its groups applied as rights. Served at `/web/login/oidc/...`.

mod flow;

use std::fmt::Display;
use std::time::{SystemTime, UNIX_EPOCH};

use flow::{authorize_url, base_url, basic_header, check_id_token, form, id_token_claims, identity, page, pkce_challenge, random, same_issuer, same_subject, secure_url, uses_basic};
use larafin_sdk::{Extension, LogLevel, Request, Response, cached_json, host};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DISCOVERY_SECS: u32 = 3600;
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
            scopes: "openid profile email".into(),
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
    #[serde(rename = "token_endpoint_auth_methods_supported", default)]
    auth_methods: Vec<String>,
}

#[derive(Deserialize)]
struct Pending {
    verifier: String,
    nonce: String,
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
        "/callback" => Ok(clear_state(callback(request, &settings).unwrap_or_else(|failure| failure))),
        _ => Err(page(404, "Unknown sign-in step.")),
    }
}

fn start(request: &Request, settings: &Settings) -> Step<Response> {
    let endpoints = discovery(&settings.issuer).map_err(|e| fail("reading the provider configuration", e))?;
    let pending = host::values("state:")
        .into_iter()
        .map(|(key, bytes)| {
            let at = serde_json::from_slice::<Pending>(&bytes).map_or(0, |p| p.at);
            (at, key)
        })
        .collect();
    for key in evict(pending, now(), STATE_KEYS - 1) {
        host::delete(&key);
    }
    let state = random(16).map_err(|e| fail("starting the sign-in", e))?;
    let verifier = random(32).map_err(|e| fail("starting the sign-in", e))?;
    let nonce = random(16).map_err(|e| fail("starting the sign-in", e))?;
    host::set(&format!("state:{state}"), json!({"verifier": verifier, "nonce": nonce, "at": now()}).to_string().as_bytes());
    let url = authorize_url(
        &endpoints.authorization_endpoint,
        &settings.client_id,
        &redirect_uri(request, settings),
        &settings.scopes,
        &state,
        &nonce,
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
    let secret = settings.client_secret.as_str();
    let basic = !secret.is_empty() && uses_basic(&endpoints.auth_methods);
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", callback.as_str()),
        ("code_verifier", pending.verifier.as_str()),
    ];
    if !basic {
        pairs.push(("client_id", settings.client_id.as_str()));
    }
    if !basic && !secret.is_empty() {
        pairs.push(("client_secret", secret));
    }
    let mut token = Request { method: "POST".into(), body: form(&pairs).into_bytes(), ..Request::get(&endpoints.token_endpoint) }
        .with_header("content-type", "application/x-www-form-urlencoded");
    if basic {
        token = token.with_header("authorization", &basic_header(&settings.client_id, secret));
    }
    let tokens: Value = answer(host::fetch(&token)).map_err(|e| fail("exchanging the code", e))?;
    let id_token = field(&tokens, "id_token").map_err(|e| fail("exchanging the code", e))?;
    let claims = id_token_claims(&id_token).ok_or_else(|| fail("exchanging the code", "the ID token has no JSON payload"))?;
    check_id_token(&claims, &settings.issuer, &settings.client_id, &pending.nonce, now()).map_err(|e| fail("exchanging the code", e))?;
    let access = field(&tokens, "access_token").map_err(|e| fail("exchanging the code", e))?;
    let userinfo = Request::get(&endpoints.userinfo_endpoint).with_header("authorization", &format!("Bearer {access}"));
    let info: Value = answer(host::fetch(&userinfo)).map_err(|e| fail("reading the user", e))?;
    if !same_subject(&claims, &info) {
        return Err(fail("reading the user", "the user info subject is not the ID token one"));
    }

    let (name, groups) = identity(&info, &settings.username_claim, &settings.groups_claim);
    let name = name.ok_or_else(|| fail("reading the user", "no user name in the claims"))?;
    if !settings.allowed_group.is_empty() && !groups.contains(&settings.allowed_group) {
        return Err(page(403, "Your account is not allowed to sign in here."));
    }
    let subject = field(&claims, "sub").map_err(|e| fail("exchanging the code", e))?;
    // an account answers to the provider identity it was linked to, never to whoever takes its name
    let key = format!("sub:{subject}");
    let known = host::get(&key).and_then(|b| String::from_utf8(b).ok()).or_else(|| migrate(&subject, &key));
    let same_name = known.is_none() && find_account(&name)?.is_some();
    let id = match link(known, same_name, settings.create_users) {
        Link::Known(id) => id,
        Link::Create => {
            let id = create_account(&name)?;
            host::set(&key, id.as_bytes());
            id
        }
        Link::Refuse(message) => return Err(page(403, message)),
    };
    // the administrator right follows the provider's admin group at every sign-in, linked accounts included
    if !settings.admin_group.is_empty() {
        let claimed = !info[settings.groups_claim.as_str()].is_null();
        if !claimed {
            host::log(LogLevel::Warn, &format!("oidc: no {} claim, the administrator right is left as it is", settings.groups_claim));
        }
        set_admin(&id, groups.contains(&settings.admin_group), claimed).map_err(|e| fail("updating the rights", e))?;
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
fn migrate(subject: &str, key: &str) -> Option<String> {
    let linked: Vec<(String, String)> =
        host::values("subject:").into_iter().map(|(k, v)| (k, String::from_utf8(v).unwrap_or_default())).collect();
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
    cached_json(&format!("discovery:{issuer}"), DISCOVERY_SECS, || {
        let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
        let document: Document = answer(host::fetch(&Request::get(&url)))?;
        let e = &document.endpoints;
        if !same_issuer(issuer, &document.issuer) {
            return Err(format!("the document declares the issuer {}", document.issuer));
        }
        if ![&e.authorization_endpoint, &e.token_endpoint, &e.userinfo_endpoint].into_iter().all(|url| secure_url(url)) {
            return Err("an endpoint is not https".into());
        }
        Ok(document.endpoints)
    })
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

/// Whether the account's administrator right changes to `wanted`: never taken from the last administrator,
/// never changed when the provider sent no groups claim (`claimed` false) at all.
fn admin_change(current: bool, wanted: bool, other_admins: usize, claimed: bool) -> bool {
    claimed && current != wanted && (wanted || other_admins > 0)
}

/// Sets the account's `IsAdministrator` to `admin`, sending its whole policy back when it changes.
fn set_admin(id: &str, admin: bool, claimed: bool) -> Result<(), String> {
    let users: Value = answer(host::api(&Request::get("/Users")))?;
    let list = users.as_array().map_or(&[][..], Vec::as_slice);
    let is_admin = |u: &Value| u["Policy"]["IsAdministrator"].as_bool() == Some(true);
    let current = list.iter().find(|u| u["Id"].as_str() == Some(id)).is_some_and(is_admin);
    let others = list.iter().filter(|u| u["Id"].as_str() != Some(id) && is_admin(u)).count();
    if !admin_change(current, admin, others, claimed) {
        return Ok(());
    }
    let user: Value = answer(host::api(&Request::get(&format!("/Users/{id}"))))?;
    let mut policy = user["Policy"].clone();
    policy["IsAdministrator"] = json!(admin);
    ok(host::api(&Request::post_json(&format!("/Users/{id}/Policy"), &policy))).map(|_| ())
}

fn redirect_uri(request: &Request, settings: &Settings) -> String {
    let header = |name: &str| request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    let proto = header("x-forwarded-proto").unwrap_or("http");
    let authority = header("x-forwarded-host").or(header("host")).unwrap_or_default();
    format!("{}/web/login/oidc/callback", base_url(&settings.public_url, proto, authority))
}

/// Expires the sign-in cookie: the callback is its last use.
fn clear_state(mut response: Response) -> Response {
    response.headers.push(("set-cookie".into(), format!("{STATE_COOKIE}=; Path=/web/login/oidc; HttpOnly; SameSite=Lax; Max-Age=0")));
    response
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
    fn the_last_administrator_keeps_the_right() {
        assert!(admin_change(false, true, 0, true));
        assert!(admin_change(true, false, 1, true));
        assert!(!admin_change(true, false, 0, true));
        assert!(!admin_change(true, true, 0, true));
    }

    #[test]
    fn an_absent_groups_claim_leaves_the_right_alone() {
        assert!(!admin_change(true, false, 1, false));
        assert!(!admin_change(true, false, 0, false));
        assert!(!admin_change(false, true, 0, false));
    }

    #[test]
    fn a_token_answer_without_id_token_is_refused() {
        assert!(field(&json!({"access_token": "a"}), "id_token").is_err());
    }

    #[test]
    fn the_oldest_pending_sign_ins_go_first() {
        let pending = vec![(990, "state:b".to_string()), (100, "state:old".into()), (995, "state:c".into()), (0, "state:dead".into())];
        assert_eq!(evict(pending.clone(), 1000, 3), vec!["state:dead".to_string(), "state:old".into()]);
        assert_eq!(evict(pending, 1000, 1), vec!["state:dead".to_string(), "state:old".into(), "state:b".into()]);
    }
}
