use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn media_browser_token_and_api_key_are_accepted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok();
    app.get(format!("/Users/Me?ApiKey={t}")).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn legacy_token_places_are_refused_until_enabled(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.get("/Users/Me").header("x-emby-token", &t).await.assert_unauthorized();
    app.get(format!("/Users/Me?api_key={t}")).await.assert_unauthorized();
    app.post("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{t}\""))
        .json(json!({ "EnableLegacyAuthorization": true })).await.assert_no_content();
    app.get("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{t}\""))
        .await.assert_ok().assert_json_path("EnableLegacyAuthorization", true);
    app.get("/Users/Me").header("x-emby-token", &t).await.assert_ok();
    app.get(format!("/Users/Me?api_key={t}")).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn public_info_reports_jellyfin_12(app: Application) -> laravel::Result<()> {
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("Version", "12.4.0");
    Ok(())
}

#[laravel::test]
async fn a_legacy_header_alone_cannot_sign_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/Users/AuthenticateByName").header("x-emby-authorization", r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#)
        .json(json!({ "Username": user.name, "Pw": "password" })).await.assert_status(400);
    Ok(())
}

#[laravel::test]
async fn a_logout_refuses_the_cached_token_at_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    app.get("/Users/Me").header("authorization", &auth).await.assert_ok();
    app.post("/Sessions/Logout").header("authorization", &auth).await.assert_no_content();
    app.get("/Users/Me").header("authorization", &auth).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn a_disabled_user_is_refused_at_once(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    app.get("/Users/Me").header("authorization", &auth).await.assert_ok();
    app.post(format!("/Users/{}/Policy", user.id.simple())).header("authorization", &admin_auth).json(json!({ "IsDisabled": true })).await.assert_no_content();
    app.get("/Users/Me").header("authorization", &auth).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn a_deleted_device_stops_passing_at_once(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    app.get("/Users/Me").header("authorization", &auth).await.assert_ok();
    app.delete("/Devices?id=d1").header("authorization", &admin_auth).await.assert_no_content();
    app.get("/Users/Me").header("authorization", &auth).await.assert_unauthorized();
    Ok(())
}
