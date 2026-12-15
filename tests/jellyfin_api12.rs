use std::collections::BTreeMap;

use app::models::{Activity, Item, ItemPerson, Library, Person, Stored, User, UserItem, LazyJson};
use laravel::db;
use laravel::model::{create, joined, update};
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
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(item)
}

#[laravel::test]
async fn an_item_lists_the_collections_holding_it(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    laravel::model::update!(admin { is_admin: true, policy: Some(app::models::UserPolicy { enable_collection_management: true, ..Default::default() }) }).await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &admin).await;
    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    app.post(format!("/collections?name=Other&ids={}", thief.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();

    app.get(format!("/Items/{}/Collections", heat.id.simple())).await.assert_status(401);
    app.get(format!("/Items/{}/Collections", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("StartIndex", 0)
        .assert_json_path("Items.0.Name", "Mann");
    app.get(format!("/Items/{}/Collections", "00000000000000000000000000000001")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn persons_filter_by_letter_case_insensitively(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    create!(Person { name: "Al Pacino" }).await?;
    create!(Person { name: "Michael Mann" }).await?;
    create!(Person { name: "ben Kingsley" }).await?;

    app.get("/Persons?nameStartsWith=al").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Al Pacino");
    app.get("/Persons?nameLessThan=b").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/Persons?nameStartsWithOrGreater=b").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "ben Kingsley")
        .assert_json_path("Items.1.Name", "Michael Mann");
    Ok(())
}

#[laravel::test]
async fn persons_filter_by_credit_type_and_item(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let alien = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien" }).await?;
    let pacino = create!(Person { name: "Al Pacino" }).await?;
    let mann = create!(Person { name: "Michael Mann" }).await?;
    let weaver = create!(Person { name: "Sigourney Weaver" }).await?;
    heat.people().attach([(&pacino, joined!(ItemPerson { kind: "Actor" })), (&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    alien.people().attach([(&weaver, joined!(ItemPerson { kind: "Actor" }))]).await?;
    let names = |url: String| {
        let app = &app;
        let token = &token;
        async move {
            let page = app.get(url).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json();
            page["Items"].as_array().unwrap().iter().map(|p| p["Name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        }
    };
    assert_eq!(names("/Persons?personTypes=Director".into()).await, ["Michael Mann"]);
    assert_eq!(names("/Persons?excludePersonTypes=Director".into()).await, ["Al Pacino", "Sigourney Weaver"]);
    assert_eq!(names(format!("/Persons?appearsInItemId={}", heat.id.simple())).await, ["Al Pacino", "Michael Mann"]);
    assert_eq!(names(format!("/Persons?parentId={}", library.id.simple())).await.len(), 3);
    Ok(())
}

#[laravel::test]
async fn a_playlist_item_is_inserted_at_its_position(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &owner).await;
    let created = app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "Name": "Friday", "Ids": [heat.id.simple().to_string()] })).await;
    let list = created.json()["Id"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items?ids={}&position=0", thief.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "Thief");
    app.post(format!("/Playlists/{list}/Items?ids={}&position=99", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 3)
        .assert_json_path("Items.2.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn the_activity_log_returns_the_limit_asked_for_beyond_500(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    laravel::model::update!(admin { is_admin: true }).await?;
    for n in 0..501 {
        create!(Activity { name: format!("Entry {n}"), kind: "PlaybackStart", user_id: Some(admin.id), item_id: None }).await?;
    }
    let token = token(&app, &admin).await;

    app.get("/System/ActivityLog/Entries?type=PlaybackStart&limit=600").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 501)
        .assert_json_path("Items.500.Name", "Entry 0");
    Ok(())
}

#[laravel::test]
async fn the_activity_log_filters_by_text_and_sorts(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    laravel::model::update!(admin { is_admin: true, name: "Annie Dare" }).await?;
    create!(Activity { name: "Heat was played", kind: "PlaybackStart", user_id: Some(admin.id), item_id: None }).await?;
    create!(Activity { name: "Thief was played", kind: "PlaybackStart", user_id: Some(admin.id), item_id: None }).await?;
    create!(Activity { name: "Login failed", kind: "AuthenticationFailed", user_id: None, item_id: None }).await?;
    let token = token(&app, &admin).await;

    app.get("/System/ActivityLog/Entries?name=played").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get("/System/ActivityLog/Entries?type=PlaybackStart&username=").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get("/System/ActivityLog/Entries?severity=Error").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/System/ActivityLog/Entries?sortBy=Name&sortOrder=Ascending").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Annie Dare is online from Box");
    app.get("/System/ActivityLog/Entries?sortBy=Name&sortOrder=Descending").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Thief was played");
    Ok(())
}

#[laravel::test]
async fn items_filter_by_exact_audio_and_subtitle_languages(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "fre" }, { "index": 2, "type": "Subtitle", "language": "eng" }])).await?;
    let mut thief = film(&library, "Thief", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "eng" }])).await?;
    update!(thief { tags: Some(LazyJson::from(vec!["Néo-noir".into(), "heist".into(), "Heist".into()])) }).await?;
    film(&library, "Collateral", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "und" }])).await?;
    let token = token(&app, &user).await;

    app.get("/Items?audioLanguages=fre&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Heat");
    app.get("/Items?audioLanguages=fr&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get("/Items?subtitleLanguages=eng&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/Items/Filters2?recursive=true&includeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("AudioLanguages.0.Value", "eng").assert_json_path("AudioLanguages.0.Name", "English (eng)").assert_json_path("Tags", json!(["Heist", "Néo-noir"]));
    Ok(())
}

#[laravel::test]
async fn items_expose_the_new_language_fields(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio", "language": "fre" }])).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(item.get("OriginalLanguage").is_none() && item.get("AlbumNormalizationGain").is_none());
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

    let sessions = app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(sessions[0].get("LastPlaybackCheckIn").is_some());
    assert_eq!(sessions[0]["LastPlaybackCheckIn"], "0001-01-01T00:00:00.0000000Z");
    assert!(sessions[0].get("NowPlayingQueueFullItems").is_none(), "removed in 12.4");

    let info = app.get(format!("/items/{}/playback_info", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!(info["MediaSources"][0]["MediaStreams"][1]["IsOriginal"], false);

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!(item["MediaStreams"][1]["IsOriginal"], false);

    let config = app.get("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    for key in ["CacheSize", "DisableLiveTvChannelUserDataName", "EnableCaseSensitiveItemIds", "EnableGroupingMoviesIntoCollections", "EnableGroupingShowsIntoCollections", "EnableNormalizedItemByNameIds", "ImageExtractionTimeoutMs", "IsPortAuthorized", "SkipDeserializationForBasicTypes"] {
        assert!(config.get(key).is_some(), "ServerConfiguration lacks {key}");
    }
    assert!(config.get("EnableGroupingIntoCollections").is_none(), "renamed in 12.4");
    Ok(())
}

#[laravel::test]
async fn streams_carry_float32_rates_and_the_localized_labels(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let streams = json!([
        { "index": 0, "type": "Video", "average_frame_rate": 23.976, "real_frame_rate": 23.976, "level": 4.1 },
        { "index": 1, "type": "Audio", "language": "eng" },
        { "index": 2, "type": "Subtitle", "language": "eng" },
    ]);
    let mut heat = film(&library, "Heat", streams).await?;
    update!(heat { community_rating: 7.272_f32 as f64 }).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!(item["CommunityRating"], 7.272);
    let [video, audio, subtitle] = [&item["MediaStreams"][0], &item["MediaStreams"][1], &item["MediaStreams"][2]];
    assert_eq!(video["AverageFrameRate"], 23.976);
    assert_eq!(video["ReferenceFrameRate"], 23.976);
    assert_eq!(video["Level"], 4.1);
    assert_eq!(video["IsAnamorphic"], false);
    assert_eq!(video["VideoRangeType"], "SDR");
    assert_eq!(audio["VideoRangeType"], "Unknown");
    assert_eq!(audio["AudioSpatialFormat"], "None");
    assert_eq!(audio["LocalizedDefault"], "Default");
    assert_eq!(audio["LocalizedExternal"], "External");
    assert!(audio.get("LocalizedForced").is_none() && video.get("LocalizedDefault").is_none());
    assert_eq!(subtitle["LocalizedForced"], "Forced");
    assert_eq!(subtitle["LocalizedHearingImpaired"], "Hearing Impaired");
    assert_eq!(subtitle["LocalizedUndefined"], "Undefined");
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let listed = app.get("/Items?Recursive=true&Fields=MediaSources").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(listed["Items"][0]["MediaSources"][0]["Id"], heat.id.simple().to_string());
    assert_eq!(listed["Items"][0]["MediaSources"][0]["MediaStreams"][1]["LocalizedDefault"], "Default");
    assert!(app.get("/Items?Recursive=true").header("authorization", &auth).await.json()["Items"][0].get("MediaSources").is_none());
    Ok(())
}

#[laravel::test]
async fn an_item_sends_its_links_and_empty_lists_and_a_series_only_a_stored_status(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut heat = film(&library, "Heat", json!([])).await?;
    let ids = BTreeMap::from([("Imdb".to_owned(), "tt0113277".to_owned()), ("Tmdb".to_owned(), "949".to_owned())]);
    update!(heat { provider_ids: Some(LazyJson::from(ids)) }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!(item["ExternalUrls"][0], json!({ "Name": "IMDb", "Url": "https://www.imdb.com/title/tt0113277" }));
    assert_eq!(item["ExternalUrls"][1], json!({ "Name": "TMDB", "Url": "https://www.themoviedb.org/movie/949" }));
    for key in ["LockedFields", "RemoteTrailers", "ProductionLocations"] {
        assert_eq!(item[key], json!([]), "{key}");
    }
    assert_eq!(item["SpecialFeatureCount"], 0);
    let show = app.get(format!("/Items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(show.get("Status").is_none(), "Jellyfin sends no Status unless one is stored");
    assert!(show.get("ProductionLocations").is_none());
    Ok(())
}

#[laravel::test]
async fn the_user_data_of_a_series_counts_its_unplayed_episodes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let mut episodes = Vec::new();
    for number in 1..=2 {
        episodes.push(create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: format!("Episode {number}"),
            sort_name: format!("Episode {number}"), index_number: number, parent_index_number: 1, runtime_seconds: 3000 }).await?);
    }
    create!(UserItem { user_id: user.id, item_id: episodes[0].id, played: true }).await?;
    let token = token(&app, &user).await;

    let path = format!("/UserItems/{}/UserData", series.id.simple());
    app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("UnplayedItemCount", 1);
    let episode = format!("/UserItems/{}/UserData", episodes[1].id.simple());
    assert!(app.get(&episode).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json().get("UnplayedItemCount").is_none());
    // Reading data never stores it: the episode never played still has no row.
    assert!(UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(episodes[1].id)).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn hidden_user_routes_still_answer(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (id, auth) = (user.id.simple().to_string(), format!("MediaBrowser Token=\"{}\"", token(&app, &user).await));
    app.post(format!("/Users/{id}/Configuration")).header("authorization", auth.as_str()).json(json!({ "SubtitleMode": "Always" })).await.assert_no_content();
    app.get("/Users/Me").header("authorization", auth.as_str()).await.assert_ok().assert_json_path("Configuration.SubtitleMode", "Always");
    app.get(format!("/Users/{id}/Suggestions")).header("authorization", auth.as_str()).await.assert_ok();
    app.get(format!("/Users/{id}/GroupingOptions")).header("authorization", auth.as_str()).await.assert_ok();
    app.get(format!("/Users/{id}/Images/Primary")).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn movie_suggestions_follow_what_was_watched(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let collateral = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    let mann = create!(Person { name: "Michael Mann" }).await?;
    heat.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    collateral.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    app.get("/Movies/Recommendations").header("authorization", auth.as_str()).await.assert_ok().assert_json_count(0);
    create!(UserItem { user_id: user.id, item_id: heat.id, played: true, last_played_at: Some(laravel::now().timestamp()) }).await?;
    app.get("/Movies/Recommendations?categoryLimit=3").header("authorization", auth.as_str()).await.assert_ok()
        .assert_json_count(2)
        .assert_json_path("0.RecommendationType", "SimilarToRecentlyPlayed").assert_json_path("0.BaselineItemName", "Heat")
        .assert_json_path("0.CategoryId", heat.id.simple().to_string()).assert_json_path("0.Items.0.Name", "Collateral")
        .assert_json_path("1.RecommendationType", "HasDirectorFromRecentlyPlayed").assert_json_path("1.BaselineItemName", "Michael Mann")
        .assert_json_path("1.Items.0.Name", "Collateral");
    Ok(())
}

#[laravel::test]
async fn lists_carry_each_video_default_tracks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec![]) }).await?;
    let show = create!(Item { library_id: library.id, kind: "Series", name: "Show", sort_name: "show", original_language: Some(String::from("fr")) }).await?;
    let media = json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" },
        { "index": 1, "type": "Audio", "language": "eng", "is_default": true }, { "index": 2, "type": "Audio", "language": "fre" }] });
    let mut episodes = Vec::new();
    for name in ["a", "b"] {
        let media = serde_json::from_value::<Stored>(media.clone()).unwrap();
        let mut episode = create!(Item { library_id: library.id, kind: "Episode", name: name, sort_name: name, series_id: show.id, parent_id: show.id }).await?;
        episode.save_media(media).await?;
        episodes.push(episode);
    }
    create!(UserItem { user_id: user.id, item_id: episodes[1].id, audio_stream_index: 1 }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.post("/Users/Configuration").header("authorization", &auth)
        .json(json!({ "AudioLanguagePreference": "OriginalLanguage", "PlayDefaultAudioTrack": false, "RememberAudioSelections": true })).await.assert_status(204);
    // The series' original language picks the first episode's track; the second keeps the one chosen while watching.
    for query in ["", "&EnableUserData=false"] {
        let listed = app.get(format!("/Items?Recursive=true&IncludeItemTypes=Episode&Fields=MediaSources{query}")).header("authorization", &auth).await.assert_ok().json();
        let audio: Vec<i64> = (0..2).map(|i| listed["Items"][i]["MediaSources"][0]["DefaultAudioStreamIndex"].as_i64().unwrap()).collect();
        assert_eq!(audio, [2, 1], "{query}");
    }
    Ok(())
}

#[laravel::test]
async fn seasons_and_episodes_send_an_empty_series_studio(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let series = create!(Item { kind: "Series", name: "Show", sort_name: "Show" }).await?;
    let season = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    for item in [&season, &series] {
        let shown = app.get(format!("/Items/{}", item.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
        assert_eq!(shown.get("SeriesStudio").and_then(|v| v.as_str()), (item.kind == "Season").then_some(""));
    }
    Ok(())
}

#[laravel::test]
async fn name_details_views_and_folders_have_chapters_and_genres_user_data(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let user_token = token(&app, &user).await;
    let get = |path: &str| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", user_token));
    let genre = get("/Genres/Drama").await.assert_ok().json();
    assert_eq!((&genre["Chapters"], &genre["UserData"]["Key"]), (&json!([]), &json!("Genre-Drama")));
    let music = get("/MusicGenres/Rock").await.assert_ok().json();
    assert_eq!(music["UserData"]["Key"], "MusicGenre-Rock");
    let listed = get("/MusicGenres").await.assert_ok().json();
    assert!(listed["Items"].as_array().unwrap().iter().all(|g| g.get("ChildCount").is_none() && g.get("SongCount").is_none()), "{listed}");
    let artist = get("/Artists/Nobody").await.assert_ok().json();
    assert_eq!(artist["UserData"]["Key"], "Artist-Nobody");
    assert_eq!(get("/Years/2001").await.assert_ok().json()["Chapters"], json!([]));
    assert_eq!(get("/Items/root").await.assert_ok().json()["Chapters"], json!([]));
    // As Jellyfin's RequiresElevation: the media folders are the administrators' alone.
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true }).await?;
    let admin_token = token(&app, &admin).await;
    let folders = app.get("/Library/MediaFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok().json();
    assert!(folders.get("Items").is_some());
    get("/Library/MediaFolders").await.assert_status(403);
    let views = get("/UserViews").await.assert_ok().json();
    assert!(views["Items"].as_array().unwrap().iter().all(|v| v["Chapters"] == json!([])));
    // Like Jellyfin, a roots listing sends DateLastMediaAdded and Chapters only when the fields are asked for.
    let roots = get("/Items").await.assert_ok().json();
    assert!(roots["Items"].as_array().unwrap().iter().all(|v| v.get("DateLastMediaAdded").is_none() && v.get("Chapters").is_none()));
    Ok(())
}

#[laravel::test]
async fn users_omit_a_missing_image_tag_and_record_the_login_activity(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _ = token(&app, &user).await;
    let me = User::find(user.id).await?.unwrap();
    assert!(me.last_activity_at.is_some());
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let shown = app.get(format!("/Users/{}", user.id.simple())).header("authorization", auth).await.assert_ok().json();
    assert!(shown.get("PrimaryImageTag").is_none());
    assert!(shown["LastActivityDate"].is_string());
    Ok(())
}

#[laravel::test]
async fn display_preferences_answer_the_guid_of_their_id(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/DisplayPreferences/usersettings?client=emby").header("authorization", &auth).await.assert_ok().assert_json_path("Id", "3ce5b65d-e116-d731-65d1-efc4a30ec35c");
    Ok(())
}

#[laravel::test]
async fn director_rows_list_one_title_per_imdb_id(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let mann = create!(Person { name: "Michael Mann" }).await?;
    heat.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    let imdb = || Some(LazyJson::from(BTreeMap::from([("Imdb".to_owned(), "tt0113277".to_owned())])));
    for (name, provider_ids) in [("Thief", imdb()), ("Manhunter", imdb()), ("Ali", None)] {
        let movie = create!(Item { library_id: library.id, kind: "Movie", name, sort_name: name, provider_ids }).await?;
        movie.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    }
    create!(UserItem { user_id: user.id, item_id: heat.id, played: true, last_played_at: Some(laravel::now().timestamp()) }).await?;
    let token = token(&app, &user).await;
    let rows = app.get("/Movies/Recommendations?categoryLimit=3").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    let director = rows.as_array().unwrap().iter().find(|r| r["RecommendationType"] == "HasDirectorFromRecentlyPlayed").unwrap();
    assert_eq!(director["Items"].as_array().unwrap().len(), 2);
    Ok(())
}
