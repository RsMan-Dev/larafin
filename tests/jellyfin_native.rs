use app::models::{Item, Library, SeriesProgress, Stored, User, UserItem};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const AUTH: &str = r#"MediaBrowser Client="Tv", Device="Salon", DeviceId="tv1", Version="1""#;

async fn login(app: &Application, user: &User) -> Value {
    app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": "password" })).await.assert_ok().json()
}

async fn token(app: &Application, user: &User) -> String {
    login(app, user).await["AccessToken"].as_str().unwrap().to_owned()
}

async fn film(library: &Library, name: &str, streams: Value) -> laravel::Result<Item> {
    let media = json!({ "container": "mkv", "streams": streams });
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(item)
}

async fn films() -> laravel::Result<Library> {
    Ok(create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?)
}

#[laravel::test]
async fn sign_ins_send_the_session_supported_commands(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let signed = login(&app, &user).await;
    assert_eq!(signed["SessionInfo"]["SupportedCommands"], json!([]));

    let token = signed["AccessToken"].as_str().unwrap().to_owned();
    let started = app.post("/QuickConnect/Initiate").header("authorization", AUTH).await.assert_ok().json();
    let (secret, code) = (started["Secret"].as_str().unwrap().to_owned(), started["Code"].as_str().unwrap().to_owned());
    app.post(format!("/QuickConnect/Authorize?code={code}")).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok();
    let quick = app.post("/Users/AuthenticateWithQuickConnect").header("authorization", AUTH).json(json!({ "Secret": secret })).await.assert_ok().json();
    assert_eq!(quick["SessionInfo"]["SupportedCommands"], json!([]));
    Ok(())
}

#[laravel::test]
async fn every_stream_sends_the_kotlin_required_flags(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = films().await?;
    // An uploaded subtitle is stored without probe flags.
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Subtitle", "codec": "srt", "is_external": true, "uploaded": true }])).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json();
    for stream in item["MediaStreams"].as_array().unwrap() {
        for key in ["IsInterlaced", "IsDefault", "IsForced", "IsHearingImpaired", "Type", "Index", "IsExternal", "IsTextSubtitleStream", "SupportsExternalStream"] {
            assert!(stream.get(key).is_some(), "{} stream lacks {key}", stream["Type"]);
        }
    }
    assert_eq!(item["MediaStreams"][1]["IsInterlaced"], false);
    Ok(())
}

#[laravel::test]
async fn playback_info_honours_the_client_play_methods_and_bitrate(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = films().await?;
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video", "codec": "h264", "bit_rate": 8000000 }, { "index": 1, "type": "Audio", "codec": "aac" }])).await?;
    let token = token(&app, &user).await;
    let url = format!("/Items/{}/PlaybackInfo", heat.id.simple());
    let profile = json!({ "DirectPlayProfiles": [{ "Container": "mkv", "Type": "Video" }], "TranscodingProfiles": [] });

    let direct = app.post(&url).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(json!({ "DeviceProfile": profile })).await.assert_ok().json();
    assert_eq!(direct["MediaSources"][0]["SupportsDirectPlay"], true);
    // As Jellyfin: only a profile with a transcoding target gets a TranscodingUrl.
    let hls = json!({ "DirectPlayProfiles": [{ "Container": "mkv", "Type": "Video" }],
        "TranscodingProfiles": [{ "Container": "ts", "Type": "Video", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "h264", "AudioCodec": "aac" }] });
    let hls_only = json!({ "EnableDirectPlay": false, "EnableDirectStream": false, "EnableTranscoding": true, "DeviceProfile": hls });
    let source = &app.post(&url).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(hls_only).await.assert_ok().json()["MediaSources"][0];
    assert_eq!(source["SupportsDirectPlay"], false);
    assert!(source["TranscodingUrl"].as_str().unwrap().contains(".m3u8"));
    let capped = app.post(&url).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(json!({ "MaxStreamingBitrate": 2000000, "DeviceProfile": hls })).await.assert_ok().json();
    assert!(capped["MediaSources"][0]["TranscodingUrl"].is_string());
    let neither = app.post(&url).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(json!({ "EnableDirectPlay": false, "EnableTranscoding": false, "DeviceProfile": profile })).await.assert_ok().json();
    assert!(neither["MediaSources"][0].get("TranscodingUrl").is_none_or(Value::is_null));
    assert_eq!(neither["MediaSources"][0]["SupportsTranscoding"], false);
    Ok(())
}

#[laravel::test]
async fn next_up_keeps_the_asked_library_and_recent_shows(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let anime = create!(Library { name: "Anime", kind: "tvshows", paths: laravel::db::Json(vec!["/media/anime".into()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let old = "2020-01-01T00:00:00Z".parse::<laravel::time::Timestamp>()?;
    for (library, title, played_at) in [(&anime, "Akira", laravel::now().timestamp()), (&shows, "Lost", old)] {
        let series = create!(Item { library_id: library.id, kind: "Series", name: title, sort_name: title }).await?;
        let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
        let first = create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "E1", sort_name: "E1", index_number: 1, parent_index_number: 1 }).await?;
        let second = create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: format!("{title} E2"), sort_name: "E2", index_number: 2, parent_index_number: 1 }).await?;
        create!(UserItem { user_id: user.id, item_id: first.id, played: true, last_played_at: played_at }).await?;
        if title == "Lost" {
            // Begun before the first episode was finished: still Lost's next episode, but a resumable one.
            create!(UserItem { user_id: user.id, item_id: second.id, position_seconds: 300, last_played_at: "2019-12-31T00:00:00Z".parse::<laravel::time::Timestamp>()? }).await?;
        }
    }
    SeriesProgress::rebuild().await?;

    app.get("/Shows/NextUp").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().assert_json_count_at("Items", 2);
    app.get(format!("/Shows/NextUp?parentId={}", shows.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_count_at("Items", 1).assert_json_path("Items.0.Name", "Lost E2");
    app.get("/Shows/NextUp?nextUpDateCutoff=2025-06-01T00:00:00").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_count_at("Items", 1).assert_json_path("Items.0.Name", "Akira E2");
    app.get("/Shows/NextUp?enableResumable=false").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_count_at("Items", 1).assert_json_path("Items.0.Name", "Akira E2");
    Ok(())
}

#[laravel::test]
async fn next_up_rewatching_offers_the_played_episode_after_the_latest(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Dune", sort_name: "Dune" }).await?;
    // Every episode seen, then the first one watched again: the show is done, but E2 comes next on a rewatch.
    for (n, day) in [(1, "2024-03-01"), (2, "2024-01-02"), (3, "2024-01-03")] {
        let episode = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Episode", name: format!("Dune E{n}"), sort_name: format!("E{n}"), index_number: n, parent_index_number: 1 }).await?;
        create!(UserItem { user_id: user.id, item_id: episode.id, played: true, last_played_at: format!("{day}T00:00:00Z").parse::<laravel::time::Timestamp>()? }).await?;
    }
    SeriesProgress::rebuild().await?;
    let next_up = |query: &str| app.get(format!("/Shows/NextUp{query}")).header("authorization", format!("MediaBrowser Token=\"{}\"", &token));

    next_up("").await.assert_ok().assert_json_count_at("Items", 0);
    next_up("?enableRewatching=true").await.assert_ok().assert_json_count_at("Items", 1).assert_json_path("Items.0.Name", "Dune E2").assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test]
async fn items_filter_by_letter_exclusion_and_program_flags(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = films().await?;
    let (lib, mut ids) = (library.id.simple(), Vec::new());
    for name in ["Alien", "Blade Runner", "Brazil"] {
        ids.push(film(&library, name, json!([])).await?.id.simple().to_string());
    }
    let list = |query: String| app.get(format!("/Items?parentId={lib}&recursive=true&includeItemTypes=Movie{query}")).header("authorization", format!("MediaBrowser Token=\"{}\"", &token));

    list("&nameStartsWith=b".into()).await.assert_ok().assert_json_count_at("Items", 2);
    list(format!("&excludeItemIds={}", ids[1])).await.assert_ok().assert_json_count_at("Items", 2).assert_json_path("Items.1.Name", "Brazil");
    // Like Jellyfin, these flags concern programmes: a movie query keeps its movies, a series flag keeps none.
    list("&isMovie=true".into()).await.assert_ok().assert_json_count_at("Items", 3);
    list("&isSeries=true".into()).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn items_sort_by_date_played(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = films().await?;
    let mut films_made = Vec::new();
    for name in ["Alien", "Brazil", "Casino"] {
        films_made.push(film(&library, name, json!([])).await?);
    }
    let base = laravel::now().timestamp().as_second();
    for (film, ago) in [(&films_made[0], 100), (&films_made[2], 200), (&films_made[1], 300)] {
        let at = laravel::time::Timestamp::from_second(base - ago)?;
        create!(UserItem { user_id: user.id, item_id: film.id, played: true, last_played_at: at }).await?;
    }

    app.get(format!("/Items?parentId={}&recursive=true&sortBy=DatePlayed&sortOrder=Descending", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Alien").assert_json_path("Items.1.Name", "Casino").assert_json_path("Items.2.Name", "Brazil");
    Ok(())
}

#[laravel::test]
async fn display_preferences_keep_null_custom_values(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let prefs = json!({ "Id": "usersettings", "SortBy": "SortName", "RememberIndexing": false, "PrimaryImageHeight": 250, "PrimaryImageWidth": 250,
        "CustomPrefs": { "a": "1", "b": null }, "ScrollDirection": "Horizontal", "ShowBackdrop": true, "RememberSorting": false, "SortOrder": "Ascending", "ShowSidebar": false, "Client": "androidtv" });
    app.post("/DisplayPreferences/usersettings?client=androidtv").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).json(prefs).await.assert_status(204);

    let stored = app.get("/DisplayPreferences/usersettings?client=androidtv").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json();
    assert_eq!(stored["CustomPrefs"], json!({ "a": "1", "b": null, "chromecastVersion": "stable", "skipForwardLength": "15000", "skipBackLength": "15000",
        "enableNextVideoInfoOverlay": "True", "tvhome": "", "dashboardTheme": "" }));
    Ok(())
}

#[laravel::test]
async fn search_hints_list_artists(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    create!(Item { kind: "Audio", name: "Heroes", sort_name: "Heroes", artists: laravel::db::Json(vec!["David Bowie".to_owned()]) }).await?;
    create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;

    let hints = app.get("/Search/Hints?searchTerm=He").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json();
    let hints = hints["SearchHints"].as_array().unwrap();
    assert_eq!(hints.len(), 2);
    assert_eq!(hints.iter().find(|h| h["Name"] == "Heroes").unwrap()["Artists"], json!(["David Bowie"]));
    assert_eq!(hints.iter().find(|h| h["Name"] == "Heat").unwrap()["Artists"], json!([]));
    Ok(())
}

#[laravel::test]
async fn reported_capabilities_show_in_sessions(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;

    app.post("/Sessions/Capabilities/Full").header("authorization", format!("MediaBrowser Token=\"{}\"", &token))
        .json(json!({ "PlayableMediaTypes": ["Video", "Audio"], "SupportedCommands": ["DisplayMessage", "SetVolume"], "SupportsMediaControl": true })).await.assert_status(204);
    let session = &app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json()[0];
    assert_eq!(session["SupportedCommands"], json!(["DisplayMessage", "SetVolume"]));
    assert_eq!(session["PlayableMediaTypes"], json!(["Video", "Audio"]));
    assert_eq!(session["Capabilities"]["SupportsMediaControl"], true);

    app.post("/Sessions/Capabilities?playableMediaTypes=Audio&supportedCommands=Play,Pause").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_status(204);
    let session = &app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json()[0];
    assert_eq!(session["SupportedCommands"], json!(["Play", "Pause"]));
    assert_eq!(session["Capabilities"]["PlayableMediaTypes"], json!(["Audio"]));
    Ok(())
}

#[laravel::test]
async fn a_token_sent_under_another_device_id_reports_to_that_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let other = r#"MediaBrowser Client="Tv", Device="Chambre", DeviceId="tv2", Version="1""#;
    app.post("/Users/AuthenticateByName").header("authorization", other).json(json!({ "Username": user.name, "Pw": "password" })).await.assert_ok();

    app.post("/Sessions/Capabilities/Full").header("authorization", format!("{other}, Token=\"{token}\""))
        .json(json!({ "PlayableMediaTypes": ["Video"], "SupportedCommands": ["DisplayMessage"] })).await.assert_status(204);
    let shown = app.get("/Sessions?deviceId=tv2").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().json();
    assert_eq!(shown[0]["PlayableMediaTypes"], json!(["Video"]));
    // Without a socket no session can be driven, so none is controllable.
    app.get(&format!("/Sessions?controllableByUserId={}", user.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok().assert_json_count(0);
    Ok(())
}
