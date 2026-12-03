use app::models::User;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn system_info_is_public_only_in_its_public_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let public = app.get("/System/Info/Public").await.assert_ok().json();
    assert!(public["ServerName"].is_string());
    assert!(public["Id"].is_string());
    app.get("/System/Info").await.assert_status(401);
    let token = token(&app, &user).await;
    let info = app.get("/System/Info").header("x-emby-token", &token).await.assert_ok().json();
    assert!(info["OperatingSystemDisplayName"].is_string());
    Ok(())
}

#[laravel::test]
async fn branding_and_quick_connect_are_open(app: Application) -> laravel::Result<()> {
    app.get("/Branding/Configuration").await.assert_ok().assert_json_path("LoginDisclaimer", "");
    assert_eq!(app.get("/QuickConnect/Enabled").await.assert_ok().json(), false);
    Ok(())
}

#[laravel::test]
async fn display_preferences_default_then_store_and_read_back(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.get("/DisplayPreferences/home").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("SortBy", "SortName");
    app.post("/DisplayPreferences/home").header("x-emby-token", &token)
        .json(serde_json::json!({ "SortBy": "DateCreated", "CustomPrefs": { "homesection0": "resume" } })).await.assert_no_content();
    app.get("/DisplayPreferences/home").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("SortBy", "DateCreated")
        .assert_json_path("CustomPrefs.homesection0", "resume");
    Ok(())
}

#[laravel::test]
async fn only_an_admin_refreshes_the_libraries(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.post("/Library/Refresh").header("x-emby-token", &token).await.assert_forbidden();
    laravel::model::update!(user { is_admin: true }).await?;
    app.post("/Library/Refresh").header("x-emby-token", &token).await.assert_no_content();
    Ok(())
}
