//! The signed-in sessions the tests start from, opened without a password: checking one costs its hash (210,000 rounds
//! for Jellyfin's), which only the tests of the sign-in itself have to pay.

use larafin_db::User;
use laravel::testing::prelude::*;

/// The token of a new session of `user` on the device `d1`.
pub async fn signed_in(user: &User) -> String {
    signed_in_on(user, "d1").await
}

/// The token of a new session of `user` on `device`.
pub async fn signed_in_on(user: &User, device: &str) -> String {
    session_on(user, device).await.1
}

/// A new session of `user` on `device`: its id, as `/Sessions` lists it, and its token.
pub async fn session_on(user: &User, device: &str) -> (String, String) {
    let (session, token) = larafin_accounts::issue_token(user, device, "Box", "Test", "1").await.expect("a session is created");
    (session.id.to_string(), token)
}

/// The `Authorization` header of `token`.
pub fn bearer(token: &str) -> String {
    format!("MediaBrowser Token=\"{token}\"")
}

/// The token `user` gets by signing in with the password every test account has: for the tests of the sign-in itself, and
/// of what it leaves behind.
pub async fn sign_in(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.assert_ok().json()["AccessToken"].as_str().unwrap().to_owned()
}
