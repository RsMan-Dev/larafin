use app::models::{Item, Library, Stored, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A fake ffmpeg that logs its arguments on each call, writes a file to each subtitle output it gets, and prints an fMP4
/// header then a fragment for `-f mp4`; a fake ffprobe that logs its calls and lists key frames at 0, 7 and 13 s.
fn fake_app() -> Application {
    static SETUP: std::sync::Once = std::sync::Once::new();
    let dir = std::env::temp_dir().join("larafin-hls-test");
    SETUP.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let calls = dir.join("calls").display().to_string();
        let ffmpeg = format!("#!/bin/sh\necho \"$*\" >> '{calls}'\nfor a in \"$@\"; do case \"$a\" in *.vtt) echo sub > \"$a\";; esac; done\ncase \"$*\" in *'-f mp4'*) printf '\\000\\000\\000\\010moov\\000\\000\\000\\010moof';; *) echo segment;; esac\n");
        let keyframes = "packet,0.000000,K__\npacket,3.000000,___\npacket,7.000000,K__\npacket,10.000000,___\npacket,13.000000,K__\nformat,0.000000,16.000000";
        let ffprobe = format!("#!/bin/sh\necho \"ffprobe $*\" >> '{calls}'\nprintf '{keyframes}\\n'\n");
        for (name, body) in [("ffmpeg", ffmpeg), ("ffprobe", ffprobe)] {
            std::fs::write(dir.join(name), body).unwrap();
            std::fs::set_permissions(dir.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
    });
    let tool = |name: &str| dir.join(name).display().to_string();
    app::testing::configure()
        .with_envs([
            ("FFMPEG", tool("ffmpeg")),
            ("FFPROBE", tool("ffprobe")),
            ("MEDIA_ROOT", dir.display().to_string()),
        ])
        .create()
}

/// Calls logged so far whose arguments contain every one of `markers`: `mpegts` for segments, `webvtt` for subtitles.
fn calls(markers: &[&str]) -> Vec<String> {
    let log = std::fs::read_to_string(std::env::temp_dir().join("larafin-hls-test/calls")).unwrap_or_default();
    log.lines()
        .filter(|l| markers.iter().all(|m| l.contains(m)))
        .map(str::to_owned)
        .collect()
}

/// A film at `path` with an H.264 video, an audio track and the `more` streams after them.
async fn film(path: &str, audio: serde_json::Value, more: serde_json::Value) -> laravel::Result<Item> {
    let library = create!(Library {
        name: "Films",
        kind: "movies",
        paths: laravel::db::Json(vec!["/media/films".into()])
    })
    .await?;
    let mut streams = vec![
        json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080, "bit_rate": 8_000_000 }),
        audio,
    ];
    streams.extend(more.as_array().cloned().unwrap_or_default());
    let media = json!({ "container": "mkv", "streams": streams });
    Ok(create!(Item {
        library_id: library.id,
        kind: "Movie",
        name: "Film",
        sort_name: "Film",
        runtime_seconds: 16,
        path: path,
        media: Some(serde_json::from_value::<Stored>(media).unwrap())
    })
    .await?)
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app
        .post("/Users/AuthenticateByName")
        .header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" }))
        .await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn segments_and_text_tracks_are_encoded_once(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let subtitles = json!([{ "index": 2, "type": "Subtitle", "codec": "subrip" }, { "index": 3, "type": "Subtitle", "codec": "ass" }]);
    let film = film("once.mkv", json!({ "index": 1, "type": "Audio" }), subtitles).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!(
        "/Videos/{id}/hls1/main/0.ts?AllowVideoStreamCopy=false&ApiKey={token}"
    ))
    .await
    .assert_ok();
    app.get(format!(
        "/Videos/{id}/hls1/main/0.ts?AllowVideoStreamCopy=false&ApiKey={token}"
    ))
    .await
    .assert_ok();
    assert_eq!(calls(&["once.mkv", "mpegts"]).len(), 1);
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.vtt?ApiKey={token}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["once.mkv", "webvtt"]).len(), 1);
    app.get(format!("/Videos/{id}/{id}/Subtitles/3/0/Stream.vtt?ApiKey={token}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["once.mkv", "webvtt"]).len(), 1);
    assert_eq!(calls(&["once.mkv", "mpegts"]).len(), 1);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_copied_video_is_cut_on_its_key_frames(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "copy.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let master = app
        .get(format!("/Videos/{id}/master.m3u8?VideoCodec=h264,hevc&AudioCodec=aac&ApiKey={token}"))
        .await
        .assert_ok()
        .text();
    let variant = "#EXT-X-STREAM-INF:BANDWIDTH=256000,AVERAGE-BANDWIDTH=256000,VIDEO-RANGE=SDR,CODECS=\"mp4a.40.2\",RESOLUTION=1920x1080";
    let query = format!("VideoCodec=h264,hevc&AudioCodec=copy&ApiKey={token}");
    assert_eq!(master, format!("#EXTM3U\n{variant}\nmain.m3u8?{query}\n"));
    let list = app
        .get(format!("/Videos/{id}/main.m3u8?{query}"))
        .await
        .assert_ok()
        .text();
    assert!(
        list.contains("#EXT-X-TARGETDURATION:7\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:7.000000, nodesc\nhls1/main/0.ts?")
            && list.contains("#EXTINF:6.000000, nodesc\nhls1/main/1.ts?"),
        "{list}"
    );
    assert!(list.contains("#EXTINF:3.000000, nodesc\nhls1/main/2.ts?"));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?{query}"))
        .await
        .assert_ok();
    let call = calls(&["copy.mkv", "mpegts"]).concat();
    assert!(
        call.contains("-copyts -start_at_zero -noaccurate_seek -ss 7.500000 -i") && call.contains("-to 13.000000"),
        "{call}"
    );
    assert!(
        call.contains("-c:v copy -bsf:v noise=drop=gte(n\\,2)")
            && call.contains("-c:a copy -bsf:a noise=drop=lt(pts*tb\\,7.000000)+gte(pts*tb\\,13.000000)"),
        "{call}"
    );
    assert_eq!(calls(&["ffprobe", "copy.mkv"]).len(), 1);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn caps_and_channels_follow_the_request(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "caps.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "dts", "channels": 6 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let query = "VideoCodec=h264&AudioCodec=aac&MaxWidth=1280&VideoBitrate=3000000&AudioBitrate=384000&TranscodingMaxAudioChannels=6";
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}&ApiKey={token}"))
        .await
        .assert_ok();
    let call = calls(&["caps.mkv", "mpegts"]).concat();
    assert!(
        call.contains("scale=w='min(iw,1280)':h='min(ih,ih)'")
            && call.contains("-c:v libx264")
            && call.contains("-maxrate 3000000 -bufsize 6000000"),
        "{call}"
    );
    assert!(call.contains("-c:a aac -ac 6 -b:a 384000"), "{call}");
    app.get(format!(
        "/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=ac3&AudioChannels=2&ApiKey={token}"
    ))
    .await
    .assert_ok();
    let calls = calls(&["caps.mkv", "mpegts"]);
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].contains("-c:a ac3 -ac 2 -b:a 256000") && !calls[1].contains("-maxrate"),
        "{}",
        calls[1]
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn text_subtitles_are_drawn_when_asked_to_encode(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let subtitles = json!([{ "index": 2, "type": "Subtitle", "codec": "subrip" }, { "index": 3, "type": "Subtitle", "codec": "ass" }]);
    let film = film(
        "subs.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        subtitles,
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!(
        "/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&SubtitleStreamIndex=3&SubtitleMethod=Encode&ApiKey={token}"
    ))
    .await
    .assert_ok();
    let call = calls(&["subs.mkv", "mpegts"]).concat();
    assert!(
        call.contains("subs.mkv:si=1,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709,scale=")
            && call.contains("[0:v:0]subtitles=filename=")
            && call.contains("-c:v libx264")
            && call.contains("-c:a copy"),
        "{call}"
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn hevc_in_fmp4_serves_its_header_as_segment_minus_one(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "hevc.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let query = format!("VideoCodec=hevc&AudioCodec=aac&SegmentContainer=mp4&ApiKey={token}");
    let list = app
        .get(format!("/Videos/{id}/main.m3u8?{query}"))
        .await
        .assert_ok()
        .text();
    assert!(
        list.contains("#EXT-X-VERSION:7\n")
            && list.contains("#EXT-X-MAP:URI=\"hls1/main/-1.mp4?")
            && list.contains("hls1/main/2.mp4?"),
        "{list}"
    );
    let header = app
        .get(format!("/Videos/{id}/hls1/main/-1.mp4?{query}"))
        .await
        .assert_ok()
        .assert_header_contains("content-type", "video/mp4")
        .text();
    assert!(header.ends_with("moov") && !header.contains("moof"));
    assert!(
        app.get(format!("/Videos/{id}/hls1/main/0.mp4?{query}"))
            .await
            .assert_ok()
            .text()
            .ends_with("moof")
    );
    let calls = calls(&["hevc.mkv", "-f mp4"]);
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].contains("-c:v libx265") && calls[0].contains("-tag:v hvc1"),
        "{}",
        calls[0]
    );
    Ok(())
}
