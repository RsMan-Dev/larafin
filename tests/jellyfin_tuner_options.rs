use app::jellyfin::live_tv::input;
use app::models::{TunerHost, User};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap())
}

#[laravel::test]
async fn a_tuner_keeps_its_options_and_jellyfins_defaults_otherwise(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake().with("tuner.test/*", client::response().body(b"#EXTM3U\n".to_vec())).prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = token(&app, &admin).await;

    let plain = app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/a.m3u" })).await.assert_ok().json();
    assert_eq!((plain["ReadAtNativeFramerate"].clone(), plain["IgnoreDts"].clone(), plain["AllowStreamSharing"].clone(), plain["FallbackMaxStreamingBitrate"].clone()), (json!(false), json!(true), json!(true), json!(30_000_000)), "{plain}");

    let options = json!({ "Type": "m3u", "Url": "https://tuner.test/b.m3u", "ReadAtNativeFramerate": true, "EnableStreamLooping": true, "IgnoreDts": false, "AllowStreamSharing": false, "ImportFavoritesOnly": true, "AllowHWTranscoding": false, "AllowFmp4TranscodingContainer": true, "FallbackMaxStreamingBitrate": 8_000_000, "UserAgent": "Tuner/1" });
    let saved = app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(options).await.assert_ok().json();
    let config = app.get("/System/Configuration/livetv").header("authorization", &auth).await.assert_ok().json();
    let stored = config["TunerHosts"].as_array().unwrap().iter().find(|h| h["Id"] == saved["Id"]).unwrap();
    for key in ["ReadAtNativeFramerate", "EnableStreamLooping", "IgnoreDts", "AllowStreamSharing", "ImportFavoritesOnly", "AllowHWTranscoding", "AllowFmp4TranscodingContainer", "FallbackMaxStreamingBitrate", "UserAgent"] {
        assert_eq!(stored[key], saved[key], "{key}: {config}");
    }
    assert_eq!((stored["ReadAtNativeFramerate"].clone(), stored["IgnoreDts"].clone(), stored["FallbackMaxStreamingBitrate"].clone(), stored["UserAgent"].clone()), (json!(true), json!(false), json!(8_000_000), json!("Tuner/1")), "{stored}");
    Ok(())
}

#[laravel::test]
async fn ffmpeg_reads_the_stream_as_the_tuner_options_say(_app: Application) -> laravel::Result<()> {
    let url = "https://tuner.test/live.ts";
    let plain = create!(TunerHost { kind: "m3u".to_owned(), url: url.to_owned(), friendly_name: None, tuner_count: 0 }).await?;
    let args = input::args(&plain, url).join(" ");
    assert!(args.contains("-fflags +genpts+igndts") && args.contains("-user_agent Mozilla/5.0") && !args.contains("-re") && !args.contains("-stream_loop"), "{args}");

    let mut host = create!(TunerHost { kind: "m3u".to_owned(), url: url.to_owned(), friendly_name: None, tuner_count: 0, read_at_native_framerate: true, enable_stream_looping: true, ignore_dts: false, user_agent: Some("Tuner/1".to_owned()), fallback_max_streaming_bitrate: 8_000_000 }).await?;
    let args = input::args(&host, url).join(" ");
    assert!(args.contains("-fflags +genpts ") && args.contains(" -re ") && args.contains("-stream_loop -1 -reconnect_at_eof 1") && args.contains("-user_agent Tuner/1"), "{args}");
    assert_eq!(input::bitrate_cap(&host).join(" "), "-maxrate 8000000 -bufsize 16000000");
    // RTSP is read at its own pace, and no ceiling means no -maxrate.
    host.fallback_max_streaming_bitrate = 0;
    assert!(!input::args(&host, "rtsp://tuner.test/1").contains(&"-re".to_owned()));
    assert!(input::bitrate_cap(&host).is_empty());
    Ok(())
}
