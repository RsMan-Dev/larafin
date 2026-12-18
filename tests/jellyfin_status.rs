use app::models::{Item, Library, User};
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
async fn live_tv_setup_lists_follow_jellyfin(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.get("/LiveTv/TunerHosts/Types").header("authorization", &auth).await.assert_ok().assert_json_path("1.Name", "HD Homerun");
    let provider = app.get("/LiveTv/ListingProviders/Default").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((&provider["EnableAllTuners"], &provider["EnabledTuners"], &provider["ChannelMappings"], &provider["MovieCategories"]), (&serde_json::json!(true), &serde_json::json!([]), &serde_json::json!([]), &serde_json::json!(["movie"])));
    assert!(provider.get("Id").is_none() && provider.get("Type").is_none());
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
    for path in ["/Environment/NetworkShares", "/Items/00000000000000000000000000000001/CriticReviews"] {
        let response = app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
        response.assert_status(404);
        assert!(response.text().is_empty(), "{path}");
    }
    // Still served by Jellyfin 12 (hidden from its OpenAPI), behind sign-in.
    let sizes = || serde_json::json!(["original"]);
    let _http = laravel::http::client::fake().with("*/configuration*", serde_json::json!({ "images": {
        "base_url": "http://image.tmdb.org/t/p/", "secure_base_url": "https://image.tmdb.org/t/p/", "backdrop_sizes": sizes(),
        "logo_sizes": sizes(), "poster_sizes": sizes(), "profile_sizes": sizes(), "still_sizes": sizes() } }));
    app.get("/Tmdb/ClientConfiguration").await.assert_status(401);
    let config = app.get("/Tmdb/ClientConfiguration").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    config.assert_status(200).assert_json_path("SecureBaseUrl", "https://image.tmdb.org/t/p/");
    Ok(())
}

#[laravel::test]
async fn a_failed_validation_is_a_400_listing_the_fields(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let body = app.post("/Playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(serde_json::json!({ "Ids": 5 })).await.assert_status(400).json();
    assert_eq!(body["title"], "One or more validation errors occurred.");
    assert!(body["errors"].as_object().is_some_and(|e| !e.is_empty()), "{body}");
    // /web keeps the framework's validation response, not the ProblemDetails.
    let web = app.post("/web/login").json(serde_json::json!({})).await;
    assert_ne!(web.status().as_u16(), 400, "/web must not get the Jellyfin 400");
    assert!(!web.text().contains("One or more validation errors occurred."));
    Ok(())
}

/// An admin and a library holding a movie, a series and its season, each named by its simple id.
async fn seed_library() -> laravel::Result<(User, [String; 3])> {
    let mut user = User::factory().create().await?;
    laravel::model::update!(user { is_admin: true }).await?;
    let library = laravel::model::create!(Library { name: "Mixed", kind: "movies", paths: laravel::db::Json(vec!["/media/mixed".into()]) }).await?;
    let movie = laravel::model::create!(Item { library_id: library.id, kind: "Movie", name: "Movie", sort_name: "Movie" }).await?;
    let series = laravel::model::create!(Item { library_id: library.id, kind: "Series", name: "Series", sort_name: "Series" }).await?;
    let season = laravel::model::create!(Item { library_id: library.id, parent_id: series.id, kind: "Season", name: "Season", sort_name: "Season" }).await?;
    Ok((user, [movie.id.simple().to_string(), series.id.simple().to_string(), season.id.simple().to_string()]))
}

#[laravel::test]
async fn display_preferences_without_a_client_are_400(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", login(&app, &user).await);
    app.get("/DisplayPreferences/home").header("authorization", &auth).await.assert_bad_request();
    app.get("/DisplayPreferences/home?client=web").header("authorization", &auth).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn channels_and_lineups_are_400_or_404_and_a_library_id_is_a_live_tv_item(app: Application) -> laravel::Result<()> {
    let (user, [movie, ..]) = seed_library().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", login(&app, &user).await);
    // No channel plugin: the id names no channel, which Jellyfin's ArgumentException makes a 400.
    app.get(format!("/Channels/{movie}/Features")).header("authorization", &auth).await.assert_bad_request();
    app.get(format!("/Channels/{movie}/Items")).header("authorization", &auth).await.assert_bad_request();
    app.get("/LiveTv/ListingProviders/Lineups").header("authorization", &auth).await.assert_status(404);
    app.get("/LiveTv/ChannelMappingOptions?providerId=abc").header("authorization", &auth).await.assert_status(404);
    // Any library item is answered with its own JSON, as GetItemById does; an unknown id is a 404.
    app.get(format!("/LiveTv/Channels/{movie}")).header("authorization", &auth).await.assert_ok().assert_json_path("Name", "Movie");
    app.get(format!("/LiveTv/Programs/{movie}")).header("authorization", &auth).await.assert_ok().assert_json_path("Name", "Movie");
    app.get("/LiveTv/Programs/00000000000000000000000000000001").header("authorization", &auth).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn items_without_media_or_of_another_kind_follow_jellyfins_lookups(app: Application) -> laravel::Result<()> {
    let (user, [movie, series, season]) = seed_library().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", login(&app, &user).await);
    // A series or a season has no media sources: ArgumentException, a 400.
    for id in [&series, &season] {
        app.get(format!("/Audio/{id}/universal")).header("authorization", &auth).await.assert_bad_request();
    }
    // The playlist lookup is typed: another item is a 404; the other mixes accept any item.
    app.get(format!("/Playlists/{movie}/InstantMix")).header("authorization", &auth).await.assert_status(404);
    app.get(format!("/Items/{movie}/InstantMix")).header("authorization", &auth).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn trailers_answer_200_where_jellyfin_fails_on_a_null_user(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", login(&app, &user).await);
    app.get("/Trailers").header("authorization", &auth).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_fallback_font_is_found_ignoring_case_and_typed_by_its_extension(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    laravel::storage::disk("local")?.put("fonts/Arial.TTF", b"font".to_vec()).await?;
    laravel::storage::disk("local")?.put("fonts/empty.ttf", Vec::new()).await?;
    let user = User::factory().create().await?;
    let token = login(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.get("/FallbackFont/Fonts/arial.ttf").header("authorization", &auth).await.assert_ok().assert_header_contains("content-type", "font/ttf");
    assert_eq!(app.get("/FallbackFont/Fonts/Arial.TTF").header("authorization", &auth).await.text(), "font");
    assert!(app.get("/FallbackFont/Fonts/empty.ttf").header("authorization", &auth).await.text().is_empty());
    Ok(())
}
