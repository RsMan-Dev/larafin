use app::models::{Activity, Item, Library, Person, User, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

async fn film(library: &Library, name: &str, streams: serde_json::Value) -> laravel::Result<Item> {
    let media = json!({ "container": "mkv", "streams": streams });
    Ok(create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100, media: Some(serde_json::from_value::<Stored>(media).unwrap()) }).await?)
}

#[laravel::test]
async fn an_item_lists_the_collections_holding_it(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    laravel::model::update!(admin { is_admin: true }).await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &admin).await;
    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("x-emby-token", &token).await.assert_ok();
    app.post(format!("/collections?name=Other&ids={}", thief.id.simple())).header("x-emby-token", &token).await.assert_ok();

    app.get(format!("/Items/{}/Collections", heat.id.simple())).await.assert_status(401);
    app.get(format!("/Items/{}/Collections", heat.id.simple())).header("x-emby-token", &token).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Mann");
    app.get(format!("/Items/{}/Collections", "00000000000000000000000000000001")).header("x-emby-token", &token).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn persons_filter_by_letter_case_insensitively(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    create!(Person { name: "Al Pacino" }).await?;
    create!(Person { name: "Michael Mann" }).await?;

    app.get("/Persons?nameStartsWith=al").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Al Pacino");
    app.get("/Persons?nameLessThan=b").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/Persons?nameStartsWithOrGreater=b").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Michael Mann");
    Ok(())
}

#[laravel::test]
async fn a_playlist_item_is_inserted_at_its_position(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &owner).await;
    let created = app.post("/playlists").header("x-emby-token", &token).json(json!({ "Name": "Friday", "Ids": [heat.id.simple().to_string()] })).await;
    let list = created.json()["Id"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items?ids={}&position=0", thief.id.simple())).header("x-emby-token", &token).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("x-emby-token", &token).await
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "Thief");
    app.post(format!("/Playlists/{list}/Items?ids={}&position=99", heat.id.simple())).header("x-emby-token", &token).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("x-emby-token", &token).await
        .assert_json_path("TotalRecordCount", 3)
        .assert_json_path("Items.2.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn the_activity_log_filters_by_text_and_sorts(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    laravel::model::update!(admin { is_admin: true }).await?;
    create!(Activity { name: "Heat was played", kind: "PlaybackStart", user_id: Some(admin.id), item_id: None }).await?;
    create!(Activity { name: "Thief was played", kind: "PlaybackStart", user_id: Some(admin.id), item_id: None }).await?;
    create!(Activity { name: "Login failed", kind: "AuthenticationFailed", user_id: None, item_id: None }).await?;
    let token = token(&app, &admin).await;

    app.get("/System/ActivityLog/Entries?name=played").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get("/System/ActivityLog/Entries?type=PlaybackStart&username=").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get("/System/ActivityLog/Entries?severity=Warning").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/System/ActivityLog/Entries?sortBy=Name&sortOrder=Ascending").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("Items.0.Name", "Annie Dare is online from Box");
    app.get("/System/ActivityLog/Entries?sortBy=Name&sortOrder=Descending").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("Items.0.Name", "Thief was played");
    Ok(())
}

#[laravel::test]
async fn items_filter_by_exact_audio_and_subtitle_languages(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "fre" }, { "index": 2, "type": "Subtitle", "language": "eng" }])).await?;
    film(&library, "Thief", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "eng" }])).await?;
    film(&library, "Collateral", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "und" }])).await?;
    let token = token(&app, &user).await;

    app.get("/Items?audioLanguages=fre&recursive=true").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Heat");
    app.get("/Items?audioLanguages=fr&recursive=true").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get("/Items?subtitleLanguages=eng&recursive=true").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/Items/Filters2?recursive=true").header("x-emby-token", &token).await.assert_ok()
        .assert_json_path("AudioLanguages.0.Value", "eng");
    Ok(())
}

#[laravel::test]
async fn items_expose_the_new_language_fields(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "fre" }])).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("x-emby-token", &token).await.assert_ok().json();
    assert!(item.get("OriginalLanguage").is_some());
    assert!(item.get("AlbumNormalizationGain").is_some());
    let stream = &item["MediaStreams"][1];
    assert_eq!(stream["IsOriginal"], false);
    assert_eq!(stream["LocalizedLanguage"], "French");
    Ok(())
}

#[laravel::test]
async fn the_sdk_required_fields_are_always_sent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "fre" }])).await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await.assert_ok().json();
    let session = &login["SessionInfo"];
    for key in ["PlayableMediaTypes", "LastActivityDate", "LastPlaybackCheckIn", "IsActive", "SupportsMediaControl", "SupportsRemoteControl", "HasCustomDeviceName"] {
        assert!(session.get(key).is_some(), "SessionInfo lacks {key}");
    }
    let token = login["AccessToken"].as_str().unwrap().to_owned();

    let sessions = app.get("/Sessions").header("x-emby-token", &token).await.assert_ok().json();
    assert!(sessions[0].get("LastPlaybackCheckIn").is_some());
    assert_eq!(sessions[0]["LastPlaybackCheckIn"], "0001-01-01T00:00:00.0000000Z");

    let info = app.get(format!("/items/{}/playback_info", heat.id.simple())).header("x-emby-token", &token).await.assert_ok().json();
    assert_eq!(info["MediaSources"][0]["MediaStreams"][1]["IsOriginal"], false);

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("x-emby-token", &token).await.assert_ok().json();
    assert_eq!(item["MediaStreams"][1]["IsOriginal"], false);

    let config = app.get("/System/Configuration").header("x-emby-token", &token).await.assert_ok().json();
    for key in ["CacheSize", "DisableLiveTvChannelUserDataName", "EnableCaseSensitiveItemIds", "EnableGroupingMoviesIntoCollections", "EnableGroupingShowsIntoCollections", "EnableNormalizedItemByNameIds", "ImageExtractionTimeoutMs", "IsPortAuthorized", "SkipDeserializationForBasicTypes"] {
        assert!(config.get(key).is_some(), "ServerConfiguration lacks {key}");
    }
    Ok(())
}
