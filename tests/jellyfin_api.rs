use laravel::testing::prelude::*;
use larafin_db::User;

#[laravel::test]
async fn any_casing_reaches_the_snake_case_route(app: Application) {
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("ProductName", "Jellyfin Server");
    app.get("/system/info/public").await.assert_ok();
}

#[laravel::test]
async fn a_device_token_authenticates_later_requests(app: Application) -> laravel::Result<()> {
    let user = larafin_db::User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.assert_ok().assert_json_path("User.Policy.IsAdministrator", false).assert_json_path("User.Id", user.id.simple().to_string().as_str());
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Name", user.name.as_str());
    app.get("/Users/Me").await.assert_unauthorized();
    app.post("/Users/AuthenticateByName").json(serde_json::json!({ "Username": user.name, "Pw": "nope" })).await.assert_unauthorized();
    let change = |current: &str| serde_json::json!({ "CurrentPw": current, "NewPw": "secret2" });
    let id = user.id.simple().to_string();
    app.post(format!("/Users/Password?userId={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(change("nope")).await.assert_forbidden();
    app.post(format!("/Users/Password?userId={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(change("password")).await.assert_no_content();
    app.post("/Users/AuthenticateByName").header("authorization", r#"MediaBrowser Client="Test", Device="Box", DeviceId="d2", Version="1""#).json(serde_json::json!({ "Username": user.name, "Pw": "secret2" })).await.assert_ok();
    // A Jellyfin hash of the new password is kept for a move back to Jellyfin.
    let kept = User::find(user.id).await?.unwrap().jellyfin_password.unwrap();
    assert!(larafin_accounts::password_matches(&kept, "secret2") && !larafin_accounts::password_matches(&kept, "password"));
    app.post("/Sessions/Logout").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn an_empty_or_null_password_is_refused_as_bad_credentials(app: Application) -> laravel::Result<()> {
    let user = larafin_db::User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    app.post("/Users/AuthenticateByName").header("authorization", auth).json(serde_json::json!({ "Username": user.name, "Pw": "" })).await.assert_unauthorized();
    app.post("/Users/AuthenticateByName").header("authorization", auth).json(serde_json::json!({ "Username": user.name, "Pw": null })).await.assert_unauthorized();
    Ok(())
}
