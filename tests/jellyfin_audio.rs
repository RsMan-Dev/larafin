use app::models::{Item, Library, User, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A media root holding one mp3 file; no ffmpeg is run, so the transcoding paths are not exercised here.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-audio-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("song.mp3"), "ID3 test audio").unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", dir.display().to_string())]).create()
}

/// The media root of `fake_app` with a fake ffmpeg that answers `TRANSCODED`, so a transcode shows in the body.
fn transcoding_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-audio-transcode-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("song.mp3"), "ID3 test audio").unwrap();
    std::fs::write(dir.join("ffmpeg"), "#!/bin/sh\necho TRANSCODED\n").unwrap();
    std::fs::set_permissions(dir.join("ffmpeg"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", dir.display().to_string()), ("FFMPEG", dir.join("ffmpeg").display().to_string())]).create()
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn audio_is_read_as_stored_redirected_to_hls_or_listed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "mp3", "bitrate": 320000, "streams": [{ "index": 0, "type": "Audio", "codec": "mp3" }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    assert_eq!(app.get(format!("/Audio/{id}/stream?ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    app.get(format!("/Audio/{id}/stream.mp3?ApiKey={token}")).header("range", "bytes=0-2").await.assert_status(206);
    assert_eq!(app.get(format!("/Audio/{id}/universal?Container=mp3&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    app.get(format!("/Audio/{id}/universal?Container=opus&TranscodingProtocol=hls&ApiKey={token}")).await.assert_redirect_contains(&format!("/audio/{id}/main.m3u8"));
    let playlist = app.get(format!("/Audio/{id}/main.m3u8?ApiKey={token}")).await.assert_ok().text();
    assert_eq!(playlist.matches("#EXTINF").count(), 5);
    assert!(playlist.contains(&format!("hls1/main/4.ts?ApiKey={token}")));
    app.post(format!("/items/{id}/playback_info")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("MediaSources.0.Container", "mp3")
        .assert_json_path("MediaSources.0.SupportsDirectPlay", true);
    let profile = json!({ "DeviceProfile": { "DirectPlayProfiles": [{ "Type": "Audio", "Container": "flac" }] } });
    app.post(format!("/items/{id}/playback_info")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(profile).await.assert_ok()
        .assert_json_path_where::<String>("MediaSources.0.TranscodingUrl", |url| url.starts_with(&format!("/audio/{id}/main.m3u8?")));
    Ok(())
}

#[laravel::test(app = transcoding_app)]
async fn stream_transcodes_into_another_container_unless_static(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "mp3", "streams": [{ "index": 0, "type": "Audio", "codec": "mp3" }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    assert_eq!(app.get(format!("/Audio/{id}/stream?Container=mp3&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    assert!(app.get(format!("/Audio/{id}/stream?Container=opus&ApiKey={token}")).await.assert_ok().text().contains("TRANSCODED"));
    assert_eq!(app.get(format!("/Audio/{id}/stream?Container=opus&Static=true&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    assert!(app.get(format!("/Audio/{id}/stream.opus?ApiKey={token}")).await.assert_ok().text().contains("TRANSCODED"));
    Ok(())
}

#[laravel::test(app = transcoding_app)]
async fn legacy_segments_exist_only_as_mp3_and_aac(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "mp3", "streams": [{ "index": 0, "type": "Audio", "codec": "mp3" }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Audio/{id}/hls/0/stream.ogg?ApiKey={token}")).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = transcoding_app)]
async fn universal_transcodes_above_the_channel_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "mp3", "bitrate": 320000, "streams": [{ "index": 0, "type": "Audio", "codec": "mp3", "channels": 6 }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    assert_eq!(app.get(format!("/Audio/{id}/universal?Container=mp3&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    assert!(app.get(format!("/Audio/{id}/universal?Container=mp3&MaxAudioChannels=2&ApiKey={token}")).await.assert_ok().text().contains("TRANSCODED"));
    Ok(())
}

#[laravel::test(app = transcoding_app)]
async fn universal_transcodes_above_the_bit_rate_limit_or_the_default_of_8_mbit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "mp3", "bitrate": 9_000_000, "streams": [{ "index": 0, "type": "Audio", "codec": "mp3" }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    assert!(app.get(format!("/Audio/{id}/universal?Container=mp3&ApiKey={token}")).await.assert_ok().text().contains("TRANSCODED"));
    assert_eq!(app.get(format!("/Audio/{id}/universal?Container=mp3&MaxStreamingBitrate=10000000&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn universal_streams_a_codec_listed_without_its_container(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let media = json!({ "container": "ogg", "bitrate": 320000, "streams": [{ "index": 0, "type": "Audio", "codec": "opus" }] });
    let mut song = create!(Item { library_id: library.id, kind: "Audio", name: "Song", sort_name: "Song", runtime_seconds: 13, path: "song.mp3" }).await?;
    song.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let (id, token) = (song.id.simple().to_string(), token(&app, &user).await);
    assert_eq!(app.get(format!("/Audio/{id}/universal?Container=opus&ApiKey={token}")).await.assert_ok().text(), "ID3 test audio");
    app.get(format!("/Audio/{id}/universal?Container=opus&TranscodingProtocol=hls&ApiKey={token}")).await.assert_redirect_contains(&format!("/audio/{id}/main.m3u8"));
    Ok(())
}
