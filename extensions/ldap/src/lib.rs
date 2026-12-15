//! Checks sign-ins against an LDAP directory (OpenLDAP, Active Directory, lldap, FreeIPA). The directory decides
//! the password; larafin keeps the account, created at the first sign-in, and its administrator right.

mod ber;
mod conn;

use base64::Engine;
use conn::{BASE, Conn, SUBTREE};
use larafin_sdk::{Extension, Request, Response, host};
use serde::Deserialize;
use serde_json::{Value, json};

const INVALID_CREDENTIALS: i64 = 49;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Settings {
    url: String,
    ca_certificate: String,
    bind_dn: String,
    bind_password: String,
    base_dn: String,
    #[serde(default = "user_filter")]
    user_filter: String,
    admin_filter: String,
    #[serde(default = "yes")]
    create_users: bool,
    allow_plaintext: bool,
}

fn user_filter() -> String {
    "(uid={username})".into()
}

fn yes() -> bool {
    true
}

/// A larafin user, as `GET /Users` lists it and `POST /Users/New` returns it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct User {
    id: String,
    name: String,
}

struct Ldap;

impl Extension for Ldap {
    fn check_password(name: String, password: String) -> Result<Option<bool>, String> {
        let settings = larafin_sdk::settings::<Settings>()?;
        if settings.url.is_empty() || settings.base_dn.is_empty() || password.is_empty() {
            return Ok(None);
        }
        let mut conn = Conn::open(&settings.url, &settings.ca_certificate, settings.allow_plaintext)?;
        service_bind(&mut conn, &settings)?;
        let filter = ber::filter(&user_filter_for(&settings, &name))?;
        let dn = match conn.search(&settings.base_dn, SUBTREE, &filter)?.as_slice() {
            [] => return Ok(None),
            [dn] => dn.clone(),
            _ => return Err("several directory entries match the user name".into()),
        };
        // read while the service account is still bound: the user's own bind comes after
        let admin = if settings.admin_filter.is_empty() { None } else { Some(is_admin(&mut conn, &settings, &dn)?) };
        match conn.bind(&dn, &password)? {
            0 => {}
            INVALID_CREDENTIALS => return Ok(Some(false)),
            code => return Err(format!("the directory answered {code} to the sign-in")),
        }
        conn.unbind();
        account(&name, admin, settings.create_users).map(Some)
    }
}

larafin_sdk::export!(Ldap);

fn user_filter_for(settings: &Settings, name: &str) -> String {
    settings.user_filter.replace("{username}", &ber::escape(name))
}

fn service_bind(conn: &mut Conn, settings: &Settings) -> Result<(), String> {
    match conn.bind(&settings.bind_dn, &settings.bind_password)? {
        0 => Ok(()),
        code => Err(format!("the directory refused the service account, code {code}")),
    }
}

/// Whether the user's entry matches the administrator filter, read with the service account already bound.
fn is_admin(conn: &mut Conn, settings: &Settings, dn: &str) -> Result<bool, String> {
    let filter = ber::filter(&settings.admin_filter)?;
    Ok(!conn.search(dn, BASE, &filter)?.is_empty())
}

/// Finds or creates larafin's account of `name`, sets its administrator right if the directory decided one.
/// False when the account is missing and must not be created. The right is set only on accounts this extension created.
fn account(name: &str, admin: Option<bool>, create: bool) -> Result<bool, String> {
    let id = match find_user(name)? {
        Some(id) => id,
        None if create => {
            let id = create_user(name)?;
            host::set(&format!("created:{id}"), b"1");
            host::set(&index_key(name), id.as_bytes());
            id
        }
        None => return Ok(false),
    };
    if let (Some(admin), true) = (admin, host::get(&format!("created:{id}")).is_some()) {
        set_admin(&id, admin)?;
    }
    Ok(true)
}

/// The key of the account id kept for a user name, in lowercase.
fn index_key(name: &str) -> String {
    format!("index:{}", name.to_lowercase())
}

/// The id of larafin's account named `name` (without regard to case). The index answers while its account still
/// has that name; otherwise the users list does, and its answer is indexed.
fn find_user(name: &str) -> Result<Option<String>, String> {
    if let Some(id) = host::get(&index_key(name)).and_then(|bytes| String::from_utf8(bytes).ok()) {
        if host::user(&id).is_some_and(|account| account.name.to_lowercase() == name.to_lowercase()) {
            return Ok(Some(id));
        }
    }
    let users: Vec<User> = api(Request::get("/Users"))?.parse()?;
    let found = users.into_iter().find(|user| user.name.to_lowercase() == name.to_lowercase());
    if let Some(user) = &found {
        host::set(&index_key(name), user.id.as_bytes());
    }
    Ok(found.map(|user| user.id))
}

/// A new account with a random password: its owner signs in through the directory only.
fn create_user(name: &str) -> Result<String, String> {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
    let password = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret);
    let created: User = api(Request::post_json("/Users/New", &json!({"Name": name, "Password": password})))?.parse()?;
    Ok(created.id)
}

fn set_admin(id: &str, admin: bool) -> Result<(), String> {
    if host::user(id).is_some_and(|account| account.is_admin == admin) {
        return Ok(());
    }
    let user: Value = api(Request::get(&format!("/Users/{id}")))?.parse()?;
    let mut policy = user["Policy"].clone();
    if policy["IsAdministrator"].as_bool() != Some(admin) {
        policy["IsAdministrator"] = json!(admin);
        api(Request::post_json(&format!("/Users/{id}/Policy"), &policy))?;
    }
    Ok(())
}

/// larafin's API as an administrator (a sign-in has no user yet); fails on any answer but 2xx.
fn api(request: Request) -> Result<Response, String> {
    let response = host::api(&request)?;
    if (200..300).contains(&response.status) {
        Ok(response)
    } else {
        Err(format!("larafin answered {} to {}", response.status, request.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_replaces_the_placeholder_escaped() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.create_users);
        assert_eq!(user_filter_for(&settings, "a*(b)\\"), r"(uid=a\2a\28b\29\5c)");
    }

    #[test]
    fn the_account_index_ignores_case() {
        assert_eq!(index_key("Alice"), index_key("alice"));
        assert_eq!(index_key("Alice"), "index:alice");
    }
}
