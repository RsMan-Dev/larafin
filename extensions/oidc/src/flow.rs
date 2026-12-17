//! The parts of the sign-in that need no provider: random values, PKCE, URLs, claims and the error page.

use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use larafin_sdk::{Response, encode};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// `len` random bytes, base64url without padding.
pub fn random(len: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The PKCE challenge of a verifier, S256.
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// `pairs` as `key=value` joined by `&`, the values percent-encoded.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect::<Vec<_>>().join("&")
}

pub fn authorize_url(endpoint: &str, client_id: &str, redirect_uri: &str, scope: &str, state: &str, nonce: &str, challenge: &str) -> String {
    let query = form(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("scope", scope),
        ("state", state),
        ("nonce", nonce),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
    ]);
    format!("{endpoint}?{query}")
}

/// The claims of an ID token's payload.
pub fn id_token_claims(token: &str) -> Option<Value> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?).ok()
}

// shortcut: signature JWKS non vérifiée (jeton reçu en TLS direct, Core §3.1.3.7.6), à ajouter si le jeton vient d'ailleurs
/// The claims an ID token must carry (Core §3.1.3.7): issuer, audience, expiry with 60 s of tolerance, issue time, nonce.
pub fn check_id_token(claims: &Value, issuer: &str, client_id: &str, nonce: &str, now: u64) -> Result<(), &'static str> {
    if !claims["iss"].as_str().is_some_and(|iss| same_issuer(issuer, iss)) {
        return Err("the ID token issuer is not the configured one");
    }
    let audience = match &claims["aud"] {
        Value::String(one) => one == client_id,
        Value::Array(list) => list.iter().any(|a| a.as_str() == Some(client_id)),
        _ => false,
    };
    if !audience {
        return Err("the ID token audience is not this client");
    }
    if claims["aud"].as_array().is_some_and(|list| list.len() > 1) && claims["azp"].as_str() != Some(client_id) {
        return Err("the ID token has several audiences and no azp for this client");
    }
    let Some(exp) = claims["exp"].as_f64() else { return Err("the ID token has no exp") };
    if exp <= now as f64 - 60.0 {
        return Err("the ID token has expired");
    }
    if !claims["iat"].is_number() {
        return Err("the ID token has no iat");
    }
    if claims["nonce"].as_str() != Some(nonce) {
        return Err("the ID token nonce does not match");
    }
    Ok(())
}

/// Whether the UserInfo subject is the ID token's one (Core §5.3.2).
pub fn same_subject(claims: &Value, info: &Value) -> bool {
    claims["sub"].as_str().is_some() && claims["sub"] == info["sub"]
}

/// Whether the token request authenticates with Basic: when the provider offers it or lists nothing (the Discovery default).
/// Post only when it is the one offered (RFC 6749 §2.3.1).
pub fn uses_basic(methods: &[String]) -> bool {
    methods.iter().any(|m| m == "client_secret_basic") || !methods.iter().any(|m| m == "client_secret_post")
}

/// The Authorization header of client_secret_basic: the form-encoded id and secret, base64ed.
pub fn basic_header(client_id: &str, secret: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{}:{}", encode(client_id), encode(secret))))
}

/// The user name (the username claim, then `preferred_username`, then `email` once verified) and the groups of a userinfo answer.
pub fn identity(info: &Value, username_claim: &str, groups_claim: &str) -> (Option<String>, Vec<String>) {
    let verified = info["email_verified"].as_bool() == Some(true);
    let name = [username_claim, "preferred_username", "email"]
        .into_iter()
        .filter(|claim| *claim != "email" || verified)
        .find_map(|claim| info[claim].as_str().filter(|s| !s.is_empty()))
        .map(str::to_owned);
    let groups = match &info[groups_claim] {
        Value::String(group) => vec![group.clone()],
        Value::Array(list) => list.iter().filter_map(|g| g.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    };
    (name, groups)
}

/// The public address larafin answers at: `public_url` without its final slash, else `proto://authority` of the request.
pub fn base_url(public_url: &str, proto: &str, authority: &str) -> String {
    if public_url.is_empty() { format!("{proto}://{authority}") } else { public_url.trim_end_matches('/').to_owned() }
}

/// https, or http to localhost or 127.0.0.1 only.
pub fn secure_url(url: &str) -> bool {
    match url.split_once("://") {
        Some(("https", _)) => true,
        Some(("http", rest)) => matches!(rest.split(['/', ':']).next(), Some("localhost" | "127.0.0.1")),
        _ => false,
    }
}

/// Whether the issuer a discovery document declares is the configured one, a final slash aside.
pub fn same_issuer(configured: &str, declared: &str) -> bool {
    configured.trim_end_matches('/') == declared.trim_end_matches('/')
}

pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// The page answered when a step fails.
pub fn page(status: u16, message: &str) -> Response {
    let html = format!(
        r#"<!doctype html><meta charset="utf-8"><title>Sign-in failed</title><h1>Sign-in failed</h1><p>{}</p><p><a href="/web/login">Back to sign-in</a></p>"#,
        escape_html(message)
    );
    Response::new(status, "text/html; charset=utf-8", html.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn form_encodes_values() {
        assert_eq!(form(&[("scope", "openid profile"), ("x", "a&b=c/é")]), "scope=openid%20profile&x=a%26b%3Dc%2F%C3%A9");
    }

    #[test]
    fn authorize_url_carries_the_pkce_parameters() {
        let url = authorize_url("https://auth.example.com/authorize", "larafin", "https://l.example/web/login/oidc/callback", "openid profile", "st", "no", "chal");
        assert_eq!(
            url,
            "https://auth.example.com/authorize?response_type=code&client_id=larafin&redirect_uri=https%3A%2F%2Fl.example%2Fweb%2Flogin%2Foidc%2Fcallback&scope=openid%20profile&state=st&nonce=no&code_challenge=chal&code_challenge_method=S256"
        );
    }

    const NOW: u64 = 1_000_000;

    fn valid_claims() -> Value {
        json!({"iss": "https://auth.example.com/", "aud": "larafin", "exp": NOW + 300, "iat": NOW, "sub": "u1", "nonce": "n-1"})
    }

    fn check(claims: &Value) -> Result<(), &'static str> {
        check_id_token(claims, "https://auth.example.com", "larafin", "n-1", NOW)
    }

    #[test]
    fn the_claims_are_read_from_the_id_token_payload() {
        let token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(r#"{"sub":"u1","nonce":"n-1"}"#));
        assert_eq!(id_token_claims(&token).unwrap()["nonce"], "n-1");
        assert!(id_token_claims("not a token").is_none());
    }

    #[test]
    fn a_valid_id_token_is_accepted() {
        assert_eq!(check(&valid_claims()), Ok(()));
        assert_eq!(check(&json!({"iss": "https://auth.example.com", "aud": ["x", "larafin"], "azp": "larafin", "exp": NOW + 1, "iat": NOW, "nonce": "n-1"})), Ok(()));
        assert_eq!(check_id_token(&valid_claims(), "https://auth.example.com", "larafin", "n-1", NOW + 340), Ok(()));
        assert!(check_id_token(&valid_claims(), "https://auth.example.com", "larafin", "n-1", NOW + 361).is_err());
    }

    #[test]
    fn a_bad_id_token_is_refused() {
        let mut claims = valid_claims();
        claims["iss"] = json!("https://evil.example.com");
        assert!(check(&claims).is_err());
        let mut claims = valid_claims();
        claims["aud"] = json!("other");
        assert!(check(&claims).is_err());
        let mut claims = valid_claims();
        claims["aud"] = json!(["larafin", "other"]);
        assert!(check(&claims).is_err());
        let mut claims = valid_claims();
        claims["exp"] = json!(NOW - 61);
        assert!(check(&claims).is_err());
        let mut claims = valid_claims();
        claims["nonce"] = json!("n-2");
        assert!(check(&claims).is_err());
        let mut claims = valid_claims();
        claims["iat"] = Value::Null;
        assert!(check(&claims).is_err());
    }

    #[test]
    fn the_userinfo_subject_must_be_the_id_token_one() {
        assert!(same_subject(&json!({"sub": "u1"}), &json!({"sub": "u1", "name": "a"})));
        assert!(!same_subject(&json!({"sub": "u1"}), &json!({"sub": "u2"})));
        assert!(!same_subject(&json!({"sub": "u1"}), &json!({})));
    }

    #[test]
    fn basic_is_used_unless_only_post_is_offered() {
        assert!(uses_basic(&[]));
        assert!(uses_basic(&["client_secret_basic".into(), "client_secret_post".into()]));
        assert!(!uses_basic(&["client_secret_post".into()]));
    }

    #[test]
    fn the_basic_header_encodes_the_secret() {
        assert_eq!(basic_header("cid", "a:b"), format!("Basic {}", STANDARD.encode("cid:a%3Ab")));
    }

    #[test]
    fn pkce_challenge_is_the_s256_of_the_verifier() {
        // Checked with `openssl dgst -sha256 -binary | base64url`; the vector of the brief does not match its verifier.
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFm-cXk"), "9plf3CbfcufHOZ2w9JRNiBPCWfgc2lHuh7FSPTfYC0g");
    }

    #[test]
    fn random_is_base64url_without_padding() {
        let value = random(32).unwrap();
        assert_eq!(value.len(), 43);
        assert!(value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    }

    #[test]
    fn identity_reads_the_name_and_the_groups() {
        let info = json!({"preferred_username": "alice", "groups": ["admins", "users"]});
        assert_eq!(identity(&info, "preferred_username", "groups"), (Some("alice".into()), vec!["admins".into(), "users".into()]));
        let info = json!({"email": "a@example.com", "email_verified": true, "groups": "users"});
        assert_eq!(identity(&info, "login", "groups"), (Some("a@example.com".into()), vec!["users".into()]));
        assert_eq!(identity(&json!({}), "login", "groups"), (None, Vec::new()));
    }

    #[test]
    fn unverified_email_is_no_user_name() {
        let info = json!({"email": "a@example.com", "email_verified": false});
        assert_eq!(identity(&info, "login", "groups").0, None);
        assert_eq!(identity(&json!({"email": "a@example.com"}), "login", "groups").0, None);
    }

    #[test]
    fn issuer_must_match_and_urls_must_be_secure() {
        assert!(same_issuer("https://auth.example.com/", "https://auth.example.com"));
        assert!(!same_issuer("https://auth.example.com", "https://evil.example.com"));
        assert!(secure_url("https://auth.example.com/token"));
        assert!(secure_url("http://localhost:9000/token"));
        assert!(secure_url("http://127.0.0.1/token"));
        assert!(!secure_url("http://auth.example.com/token"));
        assert!(!secure_url("http://localhost.example.com/token"));
    }

    #[test]
    fn base_is_the_public_url_or_the_request_address() {
        assert_eq!(base_url("https://l.example/", "http", "h:8096"), "https://l.example");
        assert_eq!(base_url("", "https", "l.example"), "https://l.example");
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(escape_html("<a href=\"x\">'&"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;");
        let body = String::from_utf8(page(400, "<b>").body).unwrap();
        assert!(body.contains("<p>&lt;b&gt;</p>"));
    }
}
