use app::models::{Channel, TunerHost, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A fake live ffmpeg: logs its call, writes one segment and the playlist next to its last argument, then keeps running.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-live-hls-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    let body = format!("#!/bin/sh\necho \"$*\" >> '{}'\nfor a; do out=\"$a\"; done\nd=$(dirname \"$out\")\necho segment > \"$d/0.ts\"\nprintf '#EXTM3U\\n#EXTINF:3.0,\\n0.ts\\n' > \"$out\"\nexec sleep 60\n", dir.join("calls").display());
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("FFMPEG", script.display().to_string())]).create()
}

fn calls() -> usize {
    std::fs::read_to_string(std::env::temp_dir().join("larafin-live-hls-test/calls")).map_or(0, |s| s.lines().count())
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn a_channel_plays_as_live_hls_shared_by_its_viewers(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let key = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{key}\"");
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News One".to_owned(), number: None, logo: None, group_title: None }).await?;
    let id = channel.id.simple().to_string();

    let info = app.post(format!("/Items/{id}/PlaybackInfo")).header("authorization", &auth).json(json!({ "AutoOpenLiveStream": true })).await.assert_ok().json();
    let source = &info["MediaSources"][0];
    assert_eq!(source["TranscodingSubProtocol"], "hls", "{info}");
    assert_eq!(source["MediaStreams"][0]["Type"], "Video", "{info}");
    let url = source["TranscodingUrl"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("/videos/{id}/master.m3u8?")), "{url}");

    let master = app.get(&url).await.assert_ok().text();
    let variant = master.lines().find(|l| l.starts_with("live.m3u8?")).unwrap_or_else(|| panic!("{master}")).to_owned();
    for _ in 0..2 {
        let live = app.get(format!("/videos/{id}/{variant}")).await.assert_ok().text();
        assert!(live.contains("hls/live/0.ts?"), "{live}");
    }
    assert_eq!(calls(), 1, "both viewers share one encode");
    assert_eq!(app.get(format!("/videos/{id}/hls/live/0.ts?ApiKey={key}")).await.assert_ok().text(), "segment\n");
    app.get(format!("/videos/{id}/hls/live/0.ts")).await.assert_status(401);

    app.post(format!("/LiveStreams/Close?LiveStreamId={id}")).header("authorization", &auth).await.assert_no_content();
    app.get(format!("/videos/{id}/hls/live/0.ts")).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_open_stream_reports_its_media_info_and_no_headend_exists(app: Application) -> laravel::Result<()> {
    let user = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News One".to_owned(), number: None, logo: None, group_title: None }).await?;
    let id = channel.id.simple().to_string();

    let info = app.get(format!("/LiveStreams/MediaInfo?LiveStreamId={id}")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!((info["MediaSource"]["LiveStreamId"].as_str(), info["MediaSource"]["Name"].as_str()), (Some(id.as_str()), Some("News One")), "{info}");
    app.get("/LiveStreams/MediaInfo?LiveStreamId=nope").header("authorization", &auth).await.assert_not_found();

    let headends = app.get("/LiveTv/ListingProviders/SchedulesDirect/Headends?Country=FRA&Location=75001").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(headends, json!([]));

    app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();
    let config = app.get("/System/Configuration/livetv").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(config["ListingProviders"][0]["Path"], "https://guide.test/xmltv.xml", "{config}");
    Ok(())
}
