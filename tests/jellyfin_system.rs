use app::models::{User, LazyJson};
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
    app.get("/DisplayPreferences/home?client=emby").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SortBy", "SortName");
    app.post("/DisplayPreferences/home?client=emby").header("authorization", format!("MediaBrowser Token=\"{}\"", token))
        .json(serde_json::json!({ "SortBy": "DateCreated", "CustomPrefs": { "homesection0": "resume" } })).await.assert_no_content();
    app.get("/DisplayPreferences/home?client=emby").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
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
    response.assert_ok().assert_header("content-length", "1000");
    // The test response only reads text: random bytes come back lossy, zeros stay zeros.
    let body = response.text();
    assert!(body.chars().filter(|c| *c == '\0').count() < 50);
    // As Jellyfin: sizes from 1 to 100 MB, the default 102400 bytes; outside that range 400.
    app.get("/Playback/BitrateTest").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_header("content-length", "102400");
    app.get("/Playback/BitrateTest?size=0").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_bad_request();
    app.get("/Playback/BitrateTest?size=100000001").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_bad_request();
    app.get("/Playback/BitrateTest?size=10000001").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_header("content-length", "10000001");
    Ok(())
}

#[laravel::test]
async fn external_updates_rescan_only_the_libraries_holding_the_item(app: Application) -> laravel::Result<()> {
    use app::models::{Item, Library};
    use laravel::model::create;
    let queue = laravel::queue::fake();
    let user = User::factory().create().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/m/films".to_owned()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/m/shows".to_owned()]) }).await?;
    let ids = |k: &str, v: &str| Some(LazyJson::from([(k.to_owned(), v.to_owned())].into_iter().collect::<std::collections::BTreeMap<_, _>>()));
    create!(Item { library_id: films.id, kind: "Movie", name: "A", sort_name: "a", path: "/m/films/a.mkv", provider_ids: ids("Imdb", "tt1") }).await?;
    create!(Item { library_id: shows.id, kind: "Series", name: "B", sort_name: "b", path: "/m/shows/b", provider_ids: ids("Tvdb", "42") }).await?;
    let scanned = |q: &laravel::queue::QueueFake| q.pushed::<app::jobs::ScanLibrary>().iter().map(|p| p.job().library_id).collect::<Vec<_>>();

    app.post("/Library/Movies/Added?imdbId=TT1").header("authorization", &auth).await.assert_no_content();
    assert_eq!(scanned(&queue), [films.id]);
    app.post("/Library/Movies/Updated?tmdbId=9").header("authorization", &auth).await.assert_no_content();
    app.post("/Library/Series/Updated?tvdbId=42").header("authorization", &auth).await.assert_no_content();
    assert_eq!(scanned(&queue), [films.id, shows.id]);
    app.post("/Library/Media/Updated").header("authorization", &auth)
        .json(serde_json::json!({ "Updates": [{ "Path": "/m/shows/b/s1/e1.mkv", "UpdateType": "Created" }] })).await.assert_no_content();
    assert_eq!(scanned(&queue), [films.id, shows.id, shows.id]);
    app.post("/Library/Media/Updated").header("authorization", &auth).json(serde_json::json!({ "Updates": [{}] })).await.assert_status(400);
    Ok(())
}

#[laravel::test]
async fn responses_tell_how_long_they_took(app: Application) -> laravel::Result<()> {
    let response = app.get("/System/Info/Public").await;
    response.assert_ok();
    let header = response.headers().get("x-response-time-ms").expect("the response time is sent");
    assert!(header.to_str().unwrap().parse::<u64>().is_ok());
    Ok(())
}
