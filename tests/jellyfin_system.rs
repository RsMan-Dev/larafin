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
    let info = app.get("/System/Info").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(info["OperatingSystemDisplayName"].is_string());
    Ok(())
}

#[laravel::test]
async fn branding_and_quick_connect_are_open(app: Application) -> laravel::Result<()> {
    app.get("/Branding/Configuration").await.assert_ok().assert_json_path("LoginDisclaimer", "");
    assert_eq!(app.get("/QuickConnect/Enabled").await.assert_ok().json(), true);
    Ok(())
}

#[laravel::test]
async fn display_preferences_default_then_store_and_read_back(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.get("/DisplayPreferences/home").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SortBy", "SortName");
    app.post("/DisplayPreferences/home").header("authorization", format!("MediaBrowser Token=\"{}\"", token))
        .json(serde_json::json!({ "SortBy": "DateCreated", "CustomPrefs": { "homesection0": "resume" } })).await.assert_no_content();
    app.get("/DisplayPreferences/home").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SortBy", "DateCreated")
        .assert_json_path("CustomPrefs.homesection0", "resume");
    Ok(())
}

#[laravel::test]
async fn only_an_admin_refreshes_the_libraries(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.post("/Library/Refresh").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_forbidden();
    laravel::model::update!(user { is_admin: true }).await?;
    app.post("/Library/Refresh").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn an_imported_jellyfin_hash_signs_in_once_then_is_upgraded(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    // pbkdf2_hmac("sha512", b"password", bytes.fromhex("00112233"), 1000)
    let jellyfin = concat!("$PBKDF2-SHA512$iterations=1000$00112233$", "3726DF244C8C96E854F24B0171ACCFC1C9097C4B68FBB83AA186792B3A7A6B873B1B82C90031839F514F30EBAA99CD3D0107925A5DC674F81A655B5E90F97DCC");
    laravel::db::table("users").filter(laravel::db::col("id").eq(user.id)).update(laravel::db::values! { password: jellyfin }).await?;
    let token = token(&app, &user).await;
    assert!(!token.is_empty());
    user = User::find(user.id).await?.unwrap();
    assert!(!user.password.as_str().starts_with("$PBKDF2"));
    Ok(())
}

#[laravel::test]
async fn the_container_probe_answers_without_a_token(app: Application) {
    assert_eq!(app.get("/health").await.assert_ok().text(), "Healthy");
}

#[laravel::test]
async fn the_bitrate_test_sends_random_bytes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let response = app.get("/Playback/BitrateTest?size=1000").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    response.assert_ok();
    // The test response only reads text: random bytes come back lossy, zeros stay zeros.
    let body = response.text();
    assert!(body.len() >= 1000 && body.chars().filter(|c| *c == '\0').count() < 50);
    Ok(())
}
