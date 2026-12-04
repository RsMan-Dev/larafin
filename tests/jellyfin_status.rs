use app::models::User;
use laravel::testing::prelude::*;

async fn login(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn an_unknown_route_outside_web_is_an_empty_404(app: Application) -> laravel::Result<()> {
    app.get("/zzz-nope").await.assert_status(404);
    assert!(app.get("/zzz-nope").await.text().is_empty());
    Ok(())
}

#[laravel::test]
async fn startup_is_open_to_an_admin_only_once_a_user_exists(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    app.get("/Startup/Configuration").await.assert_status(401);
    let token = login(&app, &user).await;
    app.get("/Startup/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_forbidden();
    laravel::model::update!(user { is_admin: true }).await?;
    let token = login(&app, &user).await;
    app.get("/Startup/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    app.get("/Startup/User").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn timer_defaults_without_a_program_are_the_series_defaults(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    app.get("/LiveTv/Timers/Defaults").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("RecordNewOnly", true)
        .assert_json_path("PrePaddingSeconds", 0)
        .assert_json_count_at("Days", 7);
    Ok(())
}

#[laravel::test]
async fn the_user_root_folder_is_the_root_folder(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let root = app.get("/Items/Root").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    let user_root = app.get(format!("/Users/{}/Items/Root", user.id)).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!(root, user_root);
    Ok(())
}

#[laravel::test]
async fn instant_mix_without_an_id_is_400_and_of_an_unknown_id_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    app.get("/Artists/InstantMix").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_bad_request();
    app.get("/Songs/00000000000000000000000000000001/InstantMix").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn an_unknown_fallback_font_is_200_with_no_body(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let font = app.get("/FallbackFont/Fonts/missing.ttf").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    font.assert_ok();
    assert!(font.text().is_empty());
    Ok(())
}

#[laravel::test]
async fn similar_artists_and_albums_of_an_unknown_id_are_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    app.get("/Artists/00000000000000000000000000000001/Similar").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    app.get("/Albums/00000000000000000000000000000001/Similar").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn an_api_error_is_a_problem_details_body(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let body = app.get("/Songs/00000000000000000000000000000001/InstantMix").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404).json();
    assert_eq!(body["title"], "Not Found");
    assert_eq!(body["status"], 404);
    assert!(body["type"].as_str().unwrap().ends_with("section-15.5.5"));
    assert!(body["traceId"].is_string());
    assert!(body["errors"].is_object());
    Ok(())
}

#[laravel::test]
async fn a_known_path_with_the_wrong_method_is_405_with_no_body(app: Application) -> laravel::Result<()> {
    let response = app.get("/QuickConnect/Initiate").await;
    response.assert_status(405);
    assert!(response.text().is_empty());
    Ok(())
}

#[laravel::test]
async fn routes_jellyfin_12_no_longer_serves_are_404_with_no_body(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    for path in ["/Environment/NetworkShares", "/Items/00000000000000000000000000000001/CriticReviews", "/Tmdb/ClientConfiguration"] {
        let response = app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
        response.assert_status(404);
        assert!(response.text().is_empty(), "{path}");
    }
    Ok(())
}

#[laravel::test]
async fn a_failed_validation_is_a_400_listing_the_fields(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let body = app.post("/Playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(serde_json::json!({ "Ids": 5 })).await.assert_status(400).json();
    assert_eq!(body["title"], "One or more validation errors occurred.");
    assert!(body["errors"].as_object().is_some_and(|e| !e.is_empty()), "{body}");
    // /web keeps the framework's validation response, not the ProblemDetails.
    let web = app.post("/web/login").json(serde_json::json!({})).await;
    assert_ne!(web.status().as_u16(), 400, "/web must not get the Jellyfin 400");
    assert!(!web.text().contains("One or more validation errors occurred."));
    Ok(())
}
