use app::models::{Activity, Item, Library, User, UserItem, Stored};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn playback_info_picks_the_default_audio_stream(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video", "codec": "h264", "bit_rate": 4000000 }, { "index": 1, "type": "Audio", "codec": "aac", "is_default": true }, { "index": 2, "type": "Subtitle", "codec": "subrip" }, { "index": 3, "type": "Subtitle", "codec": "hdmv_pgs_subtitle" }, { "index": 4, "type": "Audio", "codec": "aac" }] });
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    movie.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let token = token(&app, &user).await;
    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("MediaSources.0.Id", movie.id.simple().to_string())
        .assert_json_path("MediaSources.0.DefaultAudioStreamIndex", 1)
        .assert_json_path_where::<String>("PlaySessionId", |id| !id.is_empty())
        // As Jellyfin: without a DeviceProfile the stored source comes back as it is.
        .assert_json_path("MediaSources.0.SupportsDirectPlay", true)
        .assert_json_path("MediaSources.0.TranscodingSubProtocol", "http");
    // The tracks asked for with a MediaSourceId come back as defaults: Android TV ticks its menu from them.
    let asked = json!({ "MediaSourceId": movie.id.simple().to_string(), "AudioStreamIndex": 4, "SubtitleStreamIndex": 3, "EnableDirectPlay": false, "EnableDirectStream": false,
        "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Video", "Container": "mkv" }], "TranscodingProfiles": [{ "Type": "Video", "Container": "ts", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "h264", "AudioCodec": "aac" }] } });
    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(asked).await.assert_ok()
        .assert_json_path("MediaSources.0.DefaultAudioStreamIndex", 4)
        .assert_json_path("MediaSources.0.DefaultSubtitleStreamIndex", 3)
        .assert_json_path_where::<String>("MediaSources.0.TranscodingUrl", |url| url.contains("&AudioStreamIndex=4&"));
    let profile = json!({ "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Video", "Container": "mkv,mp4" }] } });
    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(profile).await.assert_ok()
        .assert_json_path("MediaSources.0.SupportsDirectPlay", true);
    // A copied video is cut on the key frames of a file this test has not got.
    let master = app.get(format!("/Videos/{}/master.m3u8?MediaSourceId={}&AllowVideoStreamCopy=false&StartTimeTicks=0&ApiKey={token}", movie.id.simple(), movie.id.simple())).await.assert_ok().text();
    assert!(master.starts_with("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=") && master.ends_with(&format!("\nmain.m3u8?MediaSourceId={}&AllowVideoStreamCopy=false&ApiKey={token}&AudioCodec=copy\n", movie.id.simple())), "{master}");
    // An encoded video is cut every three seconds.
    let playlist = app.get(format!("/Videos/{}/main.m3u8?AllowVideoStreamCopy=false&ApiKey={token}", movie.id.simple())).await.assert_ok().text();
    assert_eq!(playlist.matches("#EXTINF").count(), 34);
    assert!(playlist.contains(&format!("hls1/main/33.ts?AllowVideoStreamCopy=false&ApiKey={token}")), "{playlist}");
    Ok(())
}

#[laravel::test]
async fn progress_then_stop_saves_the_position_and_marks_the_film_played(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 1000 }).await?;
    let token = token(&app, &user).await;
    let report = |seconds: i64| json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": seconds * 10_000_000 });
    // Jellyfin counts the play at the start, and keeps a position between 5 % and 90 % of the runtime.
    app.post("/sessions/playing").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(report(0)).await.assert_no_content();
    app.post("/sessions/playing/progress").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(report(300)).await.assert_no_content();
    let row = UserItem::first_where(UserItem::item_id.eq(movie.id)).await?.expect("user item");
    assert_eq!((row.position_ms, row.play_count), (300_000, 1));
    let paused = json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": 300_000_000, "IsPaused": true, "PlayMethod": "Transcode" });
    app.post("/sessions/playing/progress").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(paused).await.assert_no_content();
    app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("0.NowPlayingItem.Name", "Heat").assert_json_path("0.PlayState.PositionTicks", 300_000_000)
        .assert_json_path("0.PlayState.IsPaused", true).assert_json_path("0.PlayState.PlayMethod", "DirectPlay").assert_json_path("0.PlayState.RepeatMode", "RepeatNone");
    app.post("/sessions/playing/stopped").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(report(950)).await.assert_no_content();
    let row = UserItem::first_where(UserItem::item_id.eq(movie.id)).await?.expect("user item");
    assert!(row.played);
    let session = app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(session[0]["NowPlayingItem"].is_null() && session[0]["PlayState"].get("PositionTicks").is_none());
    let stopped = Activity::query().filter(Activity::kind.eq("VideoPlaybackStopped")).get().await?;
    assert_eq!(stopped.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), [format!("{} has finished playing Heat on Box", user.name)]);
    assert_eq!(row.play_count, 1);
    assert_eq!(row.position_ms, 0);
    Ok(())
}

#[laravel::test]
async fn stream_is_not_found_without_a_file(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let token = token(&app, &user).await;
    app.get(format!("/videos/{}/stream", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    app.get(format!("/Videos/{}/stream.mkv", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn media_files_need_a_token_and_the_library(app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let other = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let id = movie.id.simple();
    let paths = [
        format!("/Videos/{id}/stream"), format!("/Videos/{id}/stream.mkv"), format!("/Audio/{id}/stream.mp3"), format!("/Audio/{id}/universal"),
        format!("/Audio/{id}/hls1/main/0.mp3"), format!("/Videos/{id}/main.m3u8"), format!("/Videos/{id}/hls1/main/0.ts"),
        format!("/Videos/{id}/{id}/Subtitles/0/Stream.srt"), format!("/Videos/{id}/{id}/Subtitles/0/0/Stream.vtt"), format!("/Videos/{id}/{id}/Subtitles/0/subtitles.m3u8"),
        format!("/Videos/{id}/{id}/Attachments/0"), format!("/Videos/{id}/Trickplay/320/tiles.m3u8"), format!("/Videos/{id}/Trickplay/320/0.jpg"),
        format!("/MediaSegments/{id}"), format!("/LiveTv/LiveStreamFiles/{id}/stream.ts"), format!("/LiveTv/LiveRecordings/{id}/stream"),
    ];
    for path in &paths {
        app.get(path).await.assert_status(401);
    }
    app.get("/GetUtcTime").await.assert_ok();
    let mut user = User::factory().create().await?;
    let policy = app::models::UserPolicy { enable_all_folders: false, enabled_folders: vec![other.id.simple().to_string()], ..Default::default() };
    update!(user { policy: Some(policy) }).await?;
    let key = token(&app, &user).await;
    // Live TV refuses a user without its permission before looking the id up.
    for path in &paths[..14] {
        app.get(path).header("authorization", format!("MediaBrowser Token=\"{key}\"")).await.assert_not_found();
        app.get(format!("{path}{}ApiKey={key}", if path.contains('?') { '&' } else { '?' })).await.assert_not_found();
    }
    let mut viewer = User::factory().create().await?;
    let policy = app::models::UserPolicy { enable_media_playback: false, ..Default::default() };
    update!(viewer { policy: Some(policy) }).await?;
    let muted = token(&app, &viewer).await;
    app.get(format!("/Videos/{id}/stream?ApiKey={muted}")).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn track_labels_follow_the_server_culture(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true }).await?;
    let token = token(&app, &admin).await;
    let mut movie = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    movie.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "type": "Audio", "index": 1, "codec": "eac3", "language": "fre", "is_default": true }] })).unwrap()).await?;
    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("MediaSources.0.MediaStreams.0.DisplayTitle", "French - Dolby Digital+ - Default");
    // The culture is cached; saving the section must replace it.
    app.post("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "UICulture": "fr-FR" })).await.assert_no_content();

    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("MediaSources.0.MediaStreams.0.DisplayTitle", "French - Dolby Digital+ - Par défaut");
    // Like Jellyfin 12, the request's Accept-Language wins over the server's culture.
    app.post(format!("/items/{}/playback_info", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).header("accept-language", "en-US,fr;q=0.8").await
        .assert_json_path("MediaSources.0.MediaStreams.0.DisplayTitle", "French - Dolby Digital+ - Default")
        .assert_header("content-language", "en-US");
    Ok(())
}

#[laravel::test]
async fn default_tracks_follow_the_user_preferences_like_jellyfin(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    // Two tracks flagged default, as in a French release: English first, French titled "French".
    let media = json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" },
        { "index": 1, "type": "Audio", "language": "eng", "is_default": true }, { "index": 2, "type": "Audio", "language": "fre", "title": "French", "is_default": true },
        { "index": 3, "type": "Subtitle", "codec": "subrip", "language": "fre" }, { "index": 4, "type": "Subtitle", "codec": "subrip", "language": "eng", "is_forced": true }] });
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Swan", sort_name: "Swan", runtime_seconds: 100, original_language: Some(String::from("en")) }).await?;
    movie.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{token}\"");
    let set = |config: serde_json::Value| app.post("/Users/Configuration").header("authorization", auth.clone()).json(config);
    let info = || app.post(format!("/Items/{}/PlaybackInfo", movie.id.simple())).header("authorization", auth.clone());
    let indices = |r: serde_json::Value| (r["MediaSources"][0]["DefaultAudioStreamIndex"].as_i64().unwrap(), r["MediaSources"][0]["DefaultSubtitleStreamIndex"].as_i64().unwrap());
    // No preference: the first default track, and in Default mode the forced subtitle.
    let body = info().await.assert_ok().json();
    assert_eq!(indices(body.clone()), (1, 4));
    // Jellyfin scores the subtitle tracks the mode allows: only the forced one here.
    let scores: Vec<_> = body["MediaSources"][0]["MediaStreams"].as_array().unwrap().iter().map(|s| s["Score"].as_i64()).collect();
    assert_eq!(scores, [None, None, None, None, Some(121221)]);
    set(json!({ "AudioLanguagePreference": "fra", "SubtitleMode": "Always", "SubtitleLanguagePreference": "fre" })).await.assert_status(204);
    let body = info().await.assert_ok().json();
    assert_eq!(indices(body.clone()), (2, 3));
    set(json!({ "AudioLanguagePreference": "OriginalLanguage", "SubtitleMode": "OnlyForced", "SubtitleLanguagePreference": "eng" })).await.assert_status(204);
    assert_eq!(indices(info().await.assert_ok().json()), (1, 4));
    set(json!({ "AudioLanguagePreference": "eng", "SubtitleMode": "None" })).await.assert_status(204);
    // As Jellyfin 12.4, "None" leaves no default subtitle at all.
    let body = info().await.assert_ok().json();
    assert_eq!(body["MediaSources"][0]["DefaultAudioStreamIndex"], 1);
    assert!(body["MediaSources"][0].get("DefaultSubtitleStreamIndex").is_none());
    // The track switched to during playback is remembered.
    app.post("/Sessions/Playing/Progress").header("authorization", auth.clone()).json(json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": 100_000_000, "AudioStreamIndex": 2 })).await;
    assert_eq!(info().await.assert_ok().json()["MediaSources"][0]["DefaultAudioStreamIndex"], 2);
    Ok(())
}

#[laravel::test]
async fn a_report_on_a_hidden_item_is_refused(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let other = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let policy = app::models::UserPolicy { enable_all_folders: false, enabled_folders: vec![other.id.simple().to_string()], ..Default::default() };
    update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let report = json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": 300_000_000 });
    app.post("/sessions/playing").header("authorization", &auth).json(report).await.assert_not_found();
    app.post(format!("/playing_items/{}", movie.id.simple())).header("authorization", &auth).await.assert_not_found();
    let session = app.get("/Sessions").header("authorization", &auth).await.assert_ok().json();
    assert!(session[0]["NowPlayingItem"].is_null());
    assert!(UserItem::first_where(UserItem::item_id.eq(movie.id)).await?.is_none());
    Ok(())
}

/// A fake ffmpeg that writes one SubRip cue to each `.srt` output, and the test films' media root.
fn subtitle_app() -> Application {
    static SETUP: std::sync::Once = std::sync::Once::new();
    let dir = std::env::temp_dir().join("larafin-playback-test");
    SETUP.call_once(|| {
        std::fs::create_dir_all(&dir).unwrap();
        let ffmpeg = r#"#!/bin/sh
for a in "$@"; do case "$a" in *.srt) printf '1\n00:00:02,000 --> 00:00:06,000\nBonjour\nLa suite\n\n' > "$a";; esac; done
"#;
        std::fs::write(dir.join("ffmpeg"), ffmpeg).unwrap();
        std::fs::set_permissions(dir.join("ffmpeg"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    });
    app::testing::configure()
        .with_envs([("FFMPEG", dir.join("ffmpeg").display().to_string()), ("MEDIA_ROOT", dir.display().to_string())])
        .create()
}

#[laravel::test(app = subtitle_app)]
async fn text_tracks_answer_as_srt_vtt_and_track_events(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100, path: "sub.mkv" }).await?;
    movie.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video", "codec": "h264" }, { "index": 2, "type": "Subtitle", "codec": "subrip" }] })).unwrap()).await?;
    let id = movie.id.simple();
    // Jellyfin's TrackEvents: ticks of 100 ns, the same route with and without the start position.
    let user = User::factory().create().await?;
    let key = token(&app, &user).await;
    for path in [format!("/Videos/{id}/{id}/Subtitles/2/Stream.js?ApiKey={key}"), format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.js?ApiKey={key}")] {
        app.get(path).await.assert_ok().assert_header("content-type", "application/json")
            .assert_json_path("TrackEvents.0.Id", "1")
            .assert_json_path("TrackEvents.0.StartPositionTicks", 20_000_000)
            .assert_json_path("TrackEvents.0.EndPositionTicks", 60_000_000)
            .assert_json_path("TrackEvents.0.Text", "Bonjour\nLa suite");
    }
    let auth = format!("MediaBrowser Token=\"{key}\"");
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.vtt")).header("authorization", &auth).await.assert_ok().assert_header("content-type", "text/vtt");
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.srt")).header("authorization", &auth).await.assert_ok().assert_header("content-type", "application/x-subrip");
    // The same track, for a user kept out of its library.
    let mut stranger = User::factory().create().await?;
    let policy = app::models::UserPolicy { enable_all_folders: false, enabled_folders: vec![], ..Default::default() };
    update!(stranger { policy: Some(policy) }).await?;
    let other = token(&app, &stranger).await;
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.vtt?ApiKey={other}")).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_attachment_is_looked_up_only_in_the_item_or_its_versions(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Heat", sort_name: "heat" }).await?;
    let other = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    app.get(format!("/Videos/{}/{}/Attachments/0", movie.id.simple(), other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_transcode_without_its_job_plays_direct_and_a_bad_report_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let report = json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": 100_000_000, "PlayMethod": "Transcode", "PlaySessionId": "gone" });
    app.post("/sessions/playing").header("authorization", auth.clone()).json(report.clone()).await.assert_no_content();
    app.get("/Sessions").header("authorization", auth.clone()).await.assert_ok().assert_json_path("0.PlayState.PlayMethod", "DirectPlay");
    app.post("/sessions/playing/ping").header("authorization", auth.clone()).await.assert_bad_request();
    app.post("/sessions/playing/ping?playSessionId=gone").header("authorization", auth.clone()).await.assert_no_content();
    let negative = json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": -1 });
    app.post("/sessions/playing/stopped").header("authorization", auth.clone()).json(negative).await.assert_bad_request();
    let failed = json!({ "ItemId": movie.id.simple().to_string(), "PositionTicks": 100_000_000, "Failed": true });
    app.post("/sessions/playing/stopped").header("authorization", auth).json(failed).await.assert_no_content();
    let row = UserItem::first_where(UserItem::item_id.eq(movie.id)).await?.expect("user item");
    // The failed stop kept the start: no position was written.
    assert_eq!(row.position_ms, 0);
    Ok(())
}

#[laravel::test]
async fn playback_info_plays_by_the_profile_the_device_registered(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    movie.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video", "codec": "h264", "bit_rate": 4000000 }, { "index": 1, "type": "Audio", "codec": "aac", "is_default": true }] })).unwrap()).await?;
    let auth = |t: &str| format!("MediaBrowser Token=\"{t}\"");
    let token = token(&app, &user).await;
    let info = format!("/items/{}/playback_info", movie.id.simple());
    app.post(&info).header("authorization", auth(&token)).await.assert_ok().assert_json_path("MediaSources.0.SupportsDirectPlay", true);
    let webm_only = json!({ "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Video", "Container": "webm" }] } });
    app.post("/Sessions/Capabilities/Full").header("authorization", auth(&token)).json(webm_only).await.assert_no_content();
    app.post(&info).header("authorization", auth(&token)).await.assert_ok().assert_json_path("MediaSources.0.SupportsDirectPlay", false);
    // A DeviceProfile in the body still wins over the registered one.
    let mkv = json!({ "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Video", "Container": "mkv,mp4" }] } });
    app.post(&info).header("authorization", auth(&token)).json(mkv).await.assert_ok().assert_json_path("MediaSources.0.SupportsDirectPlay", true);
    Ok(())
}

#[laravel::test]
async fn playback_info_for_the_android_tv_app_skips_direct_play_it_would_fail(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    movie.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video", "codec": "h264", "bit_rate": 4000000 }, { "index": 1, "type": "Audio", "codec": "aac", "is_default": true }] })).unwrap()).await?;
    let token = token(&app, &user).await;
    let info = format!("/items/{}/playback_info", movie.id.simple());
    let profile = json!({ "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Video", "Container": "mkv,mp4" }],
        "TranscodingProfiles": [{ "Type": "Video", "Container": "ts", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "h264", "AudioCodec": "aac" }] } });
    let as_client = |client: &str| format!(r#"MediaBrowser Client="{client}", Device="Box", DeviceId="d1", Version="1", Token="{token}""#);
    // The Android TV app asks the static stream without credentials, fails, and asks again with direct play off: answer that first.
    app.post(&info).header("authorization", as_client("Jellyfin for Android TV")).json(profile.clone()).await.assert_ok()
        .assert_json_path("MediaSources.0.SupportsDirectPlay", false)
        .assert_json_path_where::<String>("MediaSources.0.TranscodingUrl", |url| url.contains("ApiKey="));
    // Any other client keeps its direct play.
    app.post(&info).header("authorization", as_client("Jellyfin for Android")).json(profile).await.assert_ok()
        .assert_json_path("MediaSources.0.SupportsDirectPlay", true);
    Ok(())
}
