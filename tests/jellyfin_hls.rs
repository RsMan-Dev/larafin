use app::models::{Item, Library, Stored, User, UserPolicy};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

/// A fake ffmpeg that logs its arguments on each call, writes a file to each subtitle output it gets, writes three
/// segments from `-start_number` for `-f hls`, three from `-segment_start_number` for `-f segment`, after an fMP4 header it creates empty once its input is open and fills half a second later, and an fMP4 header then a fragment for `-f mp4`; a fake ffprobe that logs
/// its calls and lists key frames at 0, 7 and 13 s.
fn fake_app() -> Application {
    static APPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("larafin-hls-test-{}-{}", std::process::id(), APPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let calls = dir.join("calls").display().to_string();
        let ffmpeg = format!("#!/bin/sh\necho \"$*\" >> '{calls}'\n")
            + r#"for a in "$@"; do case "$a" in *.vtt|*.srt) echo sub > "$a";; *.sup) head -c 9000000 /dev/zero > "$a";; pipe:1) printf 'progressive-bytes';; esac; done
hls() {
    start=0; pat=; init=; prev=
    for a in "$@"; do case "$prev" in -start_number) start=$a;; -hls_segment_filename) pat=$a;; -hls_fmp4_init_filename) init=$a;; esac; prev=$a; done
    dir=${pat%/*}; ext=${pat##*.}
    if [ -n "$init" ]; then sleep 0.3; : > "$dir/$init"; sleep 0.5; printf '\000\000\000\010moov' > "$dir/$init"; fi
    for i in 0 1 2; do n=$((start + i)); if [ "$ext" = mp4 ]; then printf '\000\000\000\010moof' > "$dir/$n.$ext"; else echo segment > "$dir/$n.$ext"; fi; done
}
seg() {
    start=0; prev=; last=
    for a in "$@"; do case "$prev" in -segment_start_number) start=$a;; esac; prev=$a; last=$a; done
    dir=${last%/*}; ext=${last##*.}
    for i in 0 1 2; do n=$((start + i)); if [ "$ext" = mp4 ]; then printf '\000\000\000\010moof' > "$dir/$n.$ext"; else echo segment > "$dir/$n.$ext"; fi; done
}
case "$*" in *'-f hls'*) hls "$@";; *'-f segment'*) seg "$@";; *'-f mp4'*) printf '\000\000\000\010moov\000\000\000\010moof';; *) echo segment;; esac
"#;
        let keyframes = "packet,0.000000,K__\npacket,3.000000,___\npacket,7.000000,K__\npacket,10.000000,___\npacket,13.000000,K__\nformat,0.000000,16.000000";
        let ffprobe = format!("#!/bin/sh\necho \"ffprobe $*\" >> '{calls}'\nprintf '{keyframes}\\n'\n");
        for (name, body) in [("ffmpeg", ffmpeg), ("ffprobe", ffprobe)] {
            std::fs::write(dir.join(name), body).unwrap();
            std::fs::set_permissions(dir.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
    }
    let tool = |name: &str| dir.join(name).display().to_string();
    app::testing::configure()
        .with_envs([
            ("FFMPEG", tool("ffmpeg")),
            ("FFPROBE", tool("ffprobe")),
            ("MEDIA_ROOT", dir.display().to_string()),
            ("TRANSCODE_DIR", dir.join("transcodes").display().to_string()),
        ])
        .create()
}

/// The test's own directory: its media root, transcodes and journal, the folder the fake tools sit in.
fn dir() -> std::path::PathBuf {
    let config = laravel::config();
    let ffmpeg = &config.section::<app::config::transcoding::Transcoding>().ffmpeg.clone();
    std::path::Path::new(ffmpeg).parent().unwrap().to_owned()
}

/// Calls logged so far whose arguments contain every one of `markers`: `mpegts` for copied segments, `-f hls` for runs,
/// `srt` for subtitles.
fn calls(markers: &[&str]) -> Vec<String> {
    let log = std::fs::read_to_string(dir().join("calls")).unwrap_or_default();
    log.lines()
        .filter(|l| markers.iter().all(|m| l.contains(m)))
        .map(str::to_owned)
        .collect()
}

/// A film at `path` of 16 seconds with an H.264 video, an audio track and the `more` streams after them.
async fn film(path: &str, audio: serde_json::Value, more: serde_json::Value) -> laravel::Result<Item> {
    film_of(path, 16, audio, more).await
}

/// A film at `path` of `runtime` seconds, as `film`.
async fn film_of(path: &str, runtime: i32, audio: serde_json::Value, more: serde_json::Value) -> laravel::Result<Item> {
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
    let mut film = create!(Item {
        library_id: library.id,
        kind: "Movie",
        name: "Film",
        sort_name: "Film",
        runtime_seconds: runtime,
        path: path
    })
    .await?;
    film.save_media(serde_json::from_value::<Stored>(media).unwrap())
        .await?;
    Ok(film)
}

async fn token(app: &Application, user: &User) -> String {
    // One device per user: a run stops the other runs of its device, and parallel tests must not stop each other.
    let auth = format!(
        r#"MediaBrowser Client="Test", Device="Box", DeviceId="{}", Version="1""#,
        user.id.simple()
    );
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
    assert_eq!(calls(&["once.mkv", "mpegts", "-ss 0.000000"]).len(), 1);
    // One run writes the segments ahead; asking for one of them runs no ffmpeg.
    app.get(format!(
        "/Videos/{id}/hls1/main/1.ts?AllowVideoStreamCopy=false&ApiKey={token}"
    ))
    .await
    .assert_ok();
    assert_eq!(calls(&["once.mkv", "-f hls"]).len(), 1);
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.vtt?ApiKey={token}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["once.mkv", "srt"]).len(), 1);
    // Track 3 is extracted in a run of its own, as track 2 was: one more run, and no more segment runs.
    app.get(format!("/Videos/{id}/{id}/Subtitles/3/0/Stream.vtt?ApiKey={token}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["once.mkv", "srt"]).len(), 2);
    assert_eq!(calls(&["once.mkv", "mpegts", "-ss 0.000000"]).len(), 1);
    // Asking the same track again runs no ffmpeg.
    let runs = calls(&["once.mkv"]).len();
    app.get(format!("/Videos/{id}/{id}/Subtitles/3/0/Stream.vtt?ApiKey={token}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["once.mkv"]).len(), runs);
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
        .get(format!(
            "/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=h264,hevc&AudioCodec=aac&ApiKey={token}"
        ))
        .await
        .assert_ok()
        .text();
    let variant = "#EXT-X-STREAM-INF:BANDWIDTH=256000,AVERAGE-BANDWIDTH=256000,VIDEO-RANGE=SDR,CODECS=\"mp4a.40.2\",RESOLUTION=1920x1080";
    let query = format!("MediaSourceId={id}&VideoCodec=h264,hevc&AudioCodec=copy&ApiKey={token}");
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
        call.contains("-copyts -start_at_zero -noaccurate_seek -ss 7.500000 -i")
            && call.contains("-f segment -segment_format mpegts")
            && call.contains("-segment_start_number 1")
            && call.contains("-segment_times 5.9995")
            && call.contains("-c:v copy")
            && call.contains("-segment_format_options avoid_negative_ts=disabled")
            // The sound, from an input of its own, starts where the segment before ends its own.
            && call.contains("-ss 6.000000 -i")
            && call.contains("-map 1:1 -c:a copy -bsf:a noise=drop=lt(pts*tb\\,")
            && call.contains("-map_metadata -1 -map_chapters -1"),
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
    let query = "VideoCodec=h264&AudioCodec=aac&MaxWidth=1280&VideoBitrate=3000000&AudioBitrate=384000&TranscodingMaxAudioChannels=6&ClientMaxBitrate=3384000";
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}&ApiKey={token}"))
        .await
        .assert_ok();
    let call = calls(&["caps.mkv", "mpegts", "-ss 0.000000"]).concat();
    assert!(
        // The rung just under the device's max, less the audio's 384 kbit/s.
        call.contains("scale=w='min(iw,1280)':h='min(ih,720)'")
            && call.contains("-c:v libx264")
            && call.contains("-maxrate 2866412 -bufsize 5732824"),
        "{call}"
    );
    assert!(call.contains("-c:a aac -ac 6 -b:a 384000"), "{call}");
    app.get(format!(
        "/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=ac3&AudioChannels=2&ApiKey={token}"
    ))
    .await
    .assert_ok();
    let calls = calls(&["caps.mkv", "mpegts", "-ss 0.000000"]);
    assert_eq!(calls.len(), 2);
    assert!(
        // The rate the device's link was given holds for its next stream, even one whose URL has no rate.
        calls[1].contains("-c:a ac3 -ac 2 -b:a 256000") && calls[1].contains("-maxrate 2866412"),
        "{}",
        calls[1]
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_film_does_not_wait_for_the_text_subtitles_it_draws(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let subtitles = json!([{ "index": 2, "type": "Subtitle", "codec": "subrip" }, { "index": 3, "type": "Subtitle", "codec": "ass" },
        { "index": 4, "type": "Subtitle", "codec": "srt", "is_external": true, "path": "subs.fr.srt" }]);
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
    // The track is still to be read from the film: the first segment is made without it.
    assert!(!call.contains("subtitles="), "{call}");
    assert!(
        call.contains("[0:0]setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709,scale=")
            && call.contains("-c:v libx264")
            && call.contains("-c:a copy"),
        "{call}"
    );
    // One in a file of its own is drawn from the start.
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&SubtitleStreamIndex=4&SubtitleMethod=Encode&ApiKey={token}")).await.assert_ok();
    let call = calls(&["subs.mkv", "mpegts", "subtitles="]).concat();
    assert!(call.contains(",subtitles=filename=") && call.contains("subs.fr.srt[v]"), "{call}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_pgs_track_is_copied_since_ffmpeg_cannot_encode_it(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "pgs.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac" }),
        json!([{ "index": 2, "type": "Subtitle", "codec": "hdmv_pgs_subtitle" }]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let sup = app
        .get(format!("/Videos/{id}/{id}/Subtitles/2/Stream.sup?ApiKey={token}"))
        .await;
    assert_eq!(
        sup.assert_ok().text().len(),
        9_000_000,
        "a track over the 8 MiB read limit is served whole"
    );
    let call = calls(&["pgs.mkv", ".sup"]).concat();
    assert!(call.contains("-map 0:2 -c copy -f sup"), "{call}");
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
    let calls = calls(&["hevc.mkv", "-f hls"]);
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].contains("-c:v libx265")
            && calls[0].contains("-tag:v hvc1")
            && calls[0].contains("-hls_segment_type fmp4")
            && calls[0].contains("-map_chapters -1"),
        "{}",
        calls[0]
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_web_player_gets_the_fmp4_header_its_playlist_names(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "web-player.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let id = film.id.hyphenated().to_string();
    let list = app
        .get(format!(
            "/web/items/{id}/hls/main.m3u8?videoCodec=hevc&segmentContainer=mp4"
        ))
        .acting_as(&user)
        .await
        .assert_ok()
        .text();
    let map = list
        .lines()
        .find_map(|l| l.strip_prefix("#EXT-X-MAP:URI=\""))
        .and_then(|l| l.strip_suffix('"'))
        .unwrap_or_else(|| panic!("{list}"));
    let header = app.get(map).acting_as(&user).await.assert_ok().text();
    assert!(header.ends_with("moov"), "{header}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_late_segment_starts_its_run_at_its_own_cut(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film_of("late.mkv", 200, json!({ "index": 1, "type": "Audio" }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!(
        "/Videos/{id}/hls1/main/30.ts?AllowVideoStreamCopy=false&ApiKey={token}"
    ))
    .await
    .assert_ok();
    assert_eq!(
        calls(&["late.mkv", "-f hls", "-start_number 30", "-ss 90.000000"]).len(),
        1
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_fmp4_header_comes_from_the_running_job_not_a_new_one(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    // The player asks for both at once, in either order, before the first run has written the header.
    for (name, first, then) in [("late-header.mkv", "30", "-1"), ("header-first.mkv", "-1", "30")] {
        let film = film_of(
            name,
            200,
            json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
            json!([]),
        )
        .await?;
        let id = film.id.simple().to_string();
        let query = format!("VideoCodec=hevc&AudioCodec=aac&SegmentContainer=mp4&ApiKey={token}");
        let (a, b) = tokio::join!(app.get(format!("/Videos/{id}/hls1/main/{first}.mp4?{query}")), async {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            app.get(format!("/Videos/{id}/hls1/main/{then}.mp4?{query}")).await
        });
        let (header, segment) = if first == "-1" { (a, b) } else { (b, a) };
        segment.assert_ok();
        let header = header.assert_ok().text();
        assert!(header.ends_with("moov"), "{name}: {header}");
    }
    // A run from 0 for the header killed the one the player reads, which answered 503.
    assert_eq!(calls(&["late-header.mkv", "-f hls"]).len(), 1);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_header_of_a_copied_video_comes_from_the_running_run_not_one_at_segment_0(
    app: Application,
) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "copy-late.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let query = format!("VideoCodec=h264,hevc&AudioCodec=copy&SegmentContainer=mp4&ApiKey={token}");
    app.get(format!("/Videos/{id}/hls1/main/1.mp4?{query}"))
        .await
        .assert_ok();
    app.get(format!("/Videos/{id}/hls1/main/-1.mp4?{query}"))
        .await
        .assert_ok();
    let runs = calls(&["copy-late.mkv", "-f segment"]);
    assert_eq!(runs.len(), 1);
    // Copied AC-3 packets must be parsed before the moov can be written.
    assert!(
        runs[0].contains("+skip_sidx+delay_moov:use_editlist=0:avoid_negative_ts=disabled"),
        "{}",
        runs[0]
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn active_encodings_are_stopped_by_play_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.delete(format!("/Videos/ActiveEncodings?DeviceId=d&PlaySessionId=x&ApiKey={token}"))
        .await
        .assert_status(204);
    app.delete(format!("/Videos/ActiveEncodings?PlaySessionId=x&ApiKey={token}")).await.assert_bad_request();
    app.delete(format!("/Videos/ActiveEncodings?DeviceId=&PlaySessionId=x&ApiKey={token}")).await.assert_bad_request();
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn dolby_vision_is_announced_in_the_master_playlist(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library {
        name: "Films",
        kind: "movies",
        paths: laravel::db::Json(vec!["/media/films".into()])
    })
    .await?;
    let token = token(&app, &user).await;
    let master = |profile: i64, compat: i64| {
        let video = json!({ "index": 0, "type": "Video", "codec": "hevc", "profile": "Main 10", "level": 153.0, "width": 3840, "height": 2160,
            "color_transfer": "smpte2084", "color_space": "bt2020nc", "color_primaries": "bt2020",
            "dv_profile": profile, "dv_level": 6, "rpu_present_flag": 1, "bl_present_flag": 1, "dv_bl_signal_compatibility_id": compat });
        let media = json!({ "container": "mkv", "streams": [video, { "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }] });
        let (app, token) = (&app, &token);
        async move {
            let mut item = create!(Item {
                library_id: library.id,
                kind: "Movie",
                name: "Film",
                sort_name: "Film",
                runtime_seconds: 16,
                path: "dv.mkv"
            })
            .await
            .unwrap();
            item.save_media(serde_json::from_value::<Stored>(media).unwrap())
                .await
                .unwrap();
            let id = item.id.simple();
            app.get(format!(
                "/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=hevc,h264&AudioCodec=aac&hevc-rangetype=DOVI,HDR10&ApiKey={token}"
            ))
            .await
            .assert_ok()
            .text()
        }
    };
    // Profile 8.1: the HDR10 base layer, Dolby Vision as a supplemental codec, then the SDR entrance.
    let p81 = master(8, 1).await;
    let first = p81.lines().nth(1).unwrap();
    assert!(
        first.contains("VIDEO-RANGE=PQ,CODECS=\"hvc1.2.4.L153.B0,mp4a.40.2\",SUPPLEMENTAL-CODECS=\"dvh1.08.06/db1p\""),
        "{p81}"
    );
    assert!(p81.contains("VIDEO-RANGE=SDR,CODECS=\"avc1."), "{p81}");
    // Profile 5 has no base layer another codec string describes: a dvh1 entrance comes first.
    let p5 = master(5, 0).await;
    assert!(
        p5.lines()
            .nth(1)
            .unwrap()
            .contains("VIDEO-RANGE=PQ,CODECS=\"dvh1.05.06,mp4a.40.2\",RESOLUTION=3840x2160"),
        "{p5}"
    );
    assert!(
        p5.lines()
            .nth(3)
            .unwrap()
            .contains("CODECS=\"hvc1.2.4.L153.B0,mp4a.40.2\""),
        "{p5}"
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_remote_client_gets_the_adapted_sizes_and_no_lower_rate(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "abr.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "ac3", "channels": 2 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    // The device's own max is the total its URL asks: 3 Mbit/s of video and 128 kbit/s of audio.
    let query = format!(
        "MediaSourceId={id}&VideoCodec=h264&AudioCodec=aac&VideoBitrate=3000000&AudioBitrate=128000&EnableAdaptiveBitrateStreaming=true&ClientMaxBitrate=3128000&ApiKey={token}"
    );
    let master = |from: &'static str| {
        app.get(format!("/Videos/{id}/master.m3u8?{query}"))
            .header("x-forwarded-for", from)
    };
    // The main line and the sizes the ABR reaches below it (426, 640 and 854 pixels wide), each a variant of its own. All
    // announce the lowest rate: the server picks each segment's, the player's own adaptation has nothing to choose.
    assert_eq!(
        master("192.168.1.20")
            .await
            .assert_ok()
            .text()
            .matches("EXT-X-STREAM-INF")
            .count(),
        4
    );
    // 3 Mbit/s of h264 at 30 fps serves 1280 pixels wide. A client outside the local network gets the same list: the server adapts the rate, so the two
    // lower rates Jellyfin adds are left out.
    let line = |bandwidth: i64, video: i64| {
        format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},AVERAGE-BANDWIDTH={bandwidth},VIDEO-RANGE=SDR,CODECS=\"avc1.424029,mp4a.40.2\",RESOLUTION=1280x720\nmain.m3u8?{}",
            query.replace("VideoBitrate=3000000", &format!("VideoBitrate={video}"))
        )
    };
    let rung = |bandwidth: i64, size: &str, index: i64| {
        format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},AVERAGE-BANDWIDTH={bandwidth},VIDEO-RANGE=SDR,CODECS=\"avc1.424029,mp4a.40.2\",RESOLUTION={size}\nmain.m3u8?{query}&Rung={index}"
        )
    };
    assert_eq!(
        master("203.0.113.5").await.assert_ok().text(),
        format!(
            "#EXTM3U\n{}\n{}\n{}\n{}\n",
            line(300_000, 3_000_000),
            rung(300_000, "426x240", 0),
            rung(300_000, "640x360", 1),
            rung(300_000, "854x480", 2)
        )
    );
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}"))
        .await
        .assert_ok();
    let encoded = calls(&["abr.mkv", "mpegts"]);
    assert!(
        encoded[0].contains("w='min(iw,1280)':h='min(ih,720)'") && encoded[0].contains("-maxrate 2826920"),
        "{encoded:?}"
    );
    Ok(())
}

#[laravel::test]
async fn a_cached_segment_larger_than_eight_mebibytes_is_served_again(_app: Application) -> laravel::Result<()> {
    let local = laravel::storage::fake("local")?;
    let item = laravel::str::Uuid::parse_str("0b000000-0000-0000-0000-000000000009").unwrap();
    let big = vec![7u8; 9 * 1024 * 1024];
    local
        .put(
            &format!("hls-cache/{}/audio-{}s-0c-384000b-0hz/0.aac", item.simple(), app::hls::SEGMENT_SECONDS),
            big.clone(),
        )
        .await?;
    let served = app::hls::audio_segment("ffmpeg", std::path::Path::new("/nonexistent"), item, 0, "aac", &Default::default()).await?;
    assert_eq!(served.len(), big.len());
    Ok(())
}

/// A Matroska element: its id, an eight-byte size, then `body`.
fn element(id: u32, body: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = id.to_be_bytes().into_iter().skip_while(|&b| b == 0).collect();
    out.push(1);
    out.extend(&(body.len() as u64).to_be_bytes()[1..]);
    out.extend(body);
    out
}

/// A Matroska file whose index lists key frames at 0, 7 and 13 s after its clusters, found through its seek head.
pub(crate) fn indexed_matroska() -> Vec<u8> {
    let uint = |id: u32, v: u64| element(id, &v.to_be_bytes());
    let info = element(0x1549_A966, &uint(0x2A_D7B1, 1_000_000));
    let tracks = element(0x1654_AE6B, &element(0xAE, &[uint(0xD7, 2), uint(0x83, 1)].concat()));
    let cluster = element(0x1F43_B675, &uint(0xE7, 0));
    let point = |ms: u64| element(0xBB, &[uint(0xB3, ms), element(0xB7, &uint(0xF7, 2))].concat());
    let cues = element(0x1C53_BB6B, &[point(0), point(7000), point(13000)].concat());
    let seek = |at: u64| {
        element(
            0x114D_9B74,
            &element(
                0x4DBB,
                &[element(0x53AB, &0x1C53_BB6Bu32.to_be_bytes()), uint(0x53AC, at)].concat(),
            ),
        )
    };
    let at = (seek(0).len() + info.len() + tracks.len() + cluster.len()) as u64;
    let segment = [seek(at), info, tracks, cluster, cues].concat();
    [element(0x1A45_DFA3, &[]), element(0x1853_8067, &segment)].concat()
}

#[laravel::test(app = fake_app)]
async fn a_copied_matroska_is_cut_on_its_index(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    std::fs::write(
        dir().join("indexed.mkv"),
        indexed_matroska(),
    )
    .unwrap();
    let user = User::factory().create().await?;
    let film = film(
        "indexed.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let query = format!("VideoCodec=h264,hevc&AudioCodec=copy&ApiKey={token}");
    let list = app
        .get(format!("/Videos/{id}/main.m3u8?{query}"))
        .await
        .assert_ok()
        .text();
    assert!(
        list.contains("#EXTINF:7.000000, nodesc\nhls1/main/0.ts?")
            && list.contains("#EXTINF:6.000000, nodesc\nhls1/main/1.ts?")
            && list.contains("#EXTINF:3.000000, nodesc\nhls1/main/2.ts?"),
        "{list}"
    );
    // No ffprobe reads every packet of the file: only its header, and none for the segment asked.
    assert!(calls(&["ffprobe", "indexed.mkv", "packet=pts_time,flags:format"]).is_empty());
    // Only the one-packet read of the playlist (the first frame's real pts): the segment asked adds none.
    let first = calls(&["ffprobe", "indexed.mkv", "-read_intervals"]).len();
    app.get(format!("/Videos/{id}/hls1/main/1.ts?{query}"))
        .await
        .assert_ok();
    assert_eq!(calls(&["ffprobe", "indexed.mkv", "-read_intervals"]).len(), first);
    let call = calls(&["indexed.mkv", "mpegts"]).concat();
    assert!(
        call.contains("-ss 7.500000 -i") && call.contains("-f segment") && call.contains("-c:v copy"),
        "{call}"
    );
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn key_frames_of_a_long_film_are_read_past_eight_megabytes(app: Application) -> laravel::Result<()> {
    let local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film(
        "long.mkv",
        json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }),
        json!([]),
    )
    .await?;
    let filler = "packet,1.000000,___\n".repeat(500_000);
    let probe =
        format!("packet,0.000000,K__\n{filler}packet,7.000000,K__\npacket,13.000000,K__\nformat,0.000000,16.000000\n");
    local
        .put(
            &format!("hls-cache/{}/keyframes-0-0.csv", film.id.simple()),
            probe.into_bytes(),
        )
        .await?;
    let token = token(&app, &user).await;
    let list = app
        .get(format!(
            "/Videos/{}/main.m3u8?VideoCodec=h264&AudioCodec=copy&ApiKey={token}",
            film.id.simple()
        ))
        .await
        .assert_ok()
        .text();
    assert!(list.contains("#EXTINF:7.000000, nodesc\nhls1/main/0.ts?"), "{list}");
    assert!(calls(&["ffprobe", "long.mkv"]).is_empty());
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_master_playlist_needs_its_media_source(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let film = film("copy.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/master.m3u8?VideoCodec=h264&ApiKey={token}")).await.assert_bad_request();
    app.get(format!("/Videos/{id}/main.m3u8?VideoCodec=h264&ApiKey={token}")).await.assert_ok();
    Ok(())
}


async fn film_with_video(path: &str, video: serde_json::Value) -> laravel::Result<Item> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": "mkv", "streams": [video, { "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }] });
    let mut film = create!(Item { library_id: library.id, kind: "Movie", name: "Film", sort_name: "Film", runtime_seconds: 16, path: path }).await?;
    film.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(film)
}

#[laravel::test(app = fake_app)]
async fn width_and_height_scale_the_picture_to_the_size_asked(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("size.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&Width=640&Height=360&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["size.mkv", "mpegts"]).concat().contains("scale=w=640:h=360"));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&Height=360&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["size.mkv", "mpegts"]).concat().contains("scale=w=640:h=360"));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_source_deeper_than_the_bit_depth_asked_is_encoded(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080, "bit_depth": 10 });
    let film = film_with_video("deep.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&MaxVideoBitDepth=8&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["deep.mkv", "mpegts"]).concat().contains("-c:v libx264"));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&MaxVideoBitDepth=10&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["deep.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v copy")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn mpegts_m2ts_mode_is_set_when_the_client_asks(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("m2ts.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&EnableMpegtsM2TsMode=true&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["m2ts.mkv", "mpegts"]).concat().contains("-mpegts_m2ts_mode 1"));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["m2ts.mkv", "mpegts"]).last().is_some_and(|c| !c.contains("-mpegts_m2ts_mode")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn legacy_segments_are_named_by_the_playlist_live_m3u8_issues(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("legacy.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let query = "VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&PlaySessionId=s1";
    let live = app.get(format!("/Videos/{id}/live.m3u8?{query}&ApiKey={token}")).await.assert_ok().text();
    let issued = live.split("hls/").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or_default().to_owned();
    assert_eq!(issued.len(), 64, "{live}");
    app.get(format!("/Videos/{id}/hls/{issued}/0.ts?{query}&UserId={}", user.id.simple())).await.assert_ok();
    app.get(format!("/Videos/{id}/hls/{}/0.ts?{query}&UserId={}", "0".repeat(64), user.id.simple())).await.assert_status(404);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn video_stream_index_picks_the_stream_mapped_to_ffmpeg(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let more = json!([{ "index": 2, "type": "Video", "codec": "h264", "width": 1280, "height": 720 }]);
    let film = film("vidindex.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), more).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&VideoStreamIndex=2&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["vidindex.mkv", "mpegts"]).concat().contains("[0:2]"));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&VideoStreamIndex=2&ApiKey={token}"))
        .await
        .assert_ok();
    assert!(calls(&["vidindex.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-map 0:2")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn start_time_ticks_are_refused_by_a_dynamic_segment_but_ignored_by_the_playlist(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("start.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let plain = app.get(format!("/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=h264&AudioCodec=aac&ApiKey={token}")).await.assert_ok().text();
    let shifted = app.get(format!("/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=h264&AudioCodec=aac&StartTimeTicks=50000000&ApiKey={token}")).await.assert_ok().text();
    assert_eq!(plain, shifted);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&StartTimeTicks=50000000&ApiKey={token}")).await.assert_bad_request();
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&StartTimeTicks=0&ApiKey={token}")).await.assert_ok();
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn copy_timestamps_and_min_segments_leave_the_hls_output_unchanged(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("copyts.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let plain = app.get(format!("/Videos/{id}/main.m3u8?VideoCodec=h264&AudioCodec=aac&ApiKey={token}")).await.assert_ok().text();
    let asked = app.get(format!("/Videos/{id}/main.m3u8?VideoCodec=h264&AudioCodec=aac&CopyTimestamps=true&MinSegments=3&ApiKey={token}")).await.assert_ok().text();
    assert_eq!(plain, asked.replace("&CopyTimestamps=true&MinSegments=3", ""));
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&CopyTimestamps=true&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["copyts.mkv", "mpegts"]).concat().contains("-copyts"));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn require_avc_encodes_a_source_that_is_not_avc(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080, "is_avc": false });
    let film = film_with_video("avc.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&RequireAvc=true&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["avc.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v libx264")));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["avc.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v copy")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn require_non_anamorphic_encodes_an_anamorphic_source(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 720, "height": 576, "is_anamorphic": true });
    let film = film_with_video("ana.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&RequireNonAnamorphic=true&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["ana.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v libx264")));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["ana.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v copy")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn max_ref_frames_encodes_a_source_with_more_reference_frames(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080, "ref_frames": 8 });
    let film = film_with_video("refs.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&MaxRefFrames=4&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["refs.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v libx264")));
    app.get(format!("/Videos/{id}/hls1/main/1.ts?VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=true&MaxRefFrames=8&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["refs.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v copy")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_legacy_segment_keeps_the_limits_of_the_user_its_id_names(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let mut limited = User::factory().create().await?;
    update!(limited { policy: Some(UserPolicy { enable_all_folders: true, enable_video_playback_transcoding: false, ..Default::default() }) }).await?;
    let open = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 });
    let film = film_with_video("bound.mkv", video).await?;
    let id = film.id.simple().to_string();
    let (token_limited, token_open) = (token(&app, &limited).await, token(&app, &open).await);
    let body = app.get(format!("/Videos/{id}/live.m3u8?VideoCodec=h264&AllowVideoStreamCopy=false&ApiKey={token_limited}")).await.assert_ok().text();
    let legacy = body.lines().find(|l| l.starts_with("hls/")).and_then(|l| l.split('/').nth(1)).unwrap().to_owned();
    app.get(format!("/Videos/{id}/hls/{legacy}/0.ts?VideoCodec=h264&AllowVideoStreamCopy=false&AudioCodec=aac&ApiKey={token_limited}&UserId={}", limited.id.simple())).await.assert_ok();
    assert!(calls(&["bound.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v copy")));
    let other = app.get(format!("/Videos/{id}/live.m3u8?VideoCodec=h264&AllowVideoStreamCopy=false&ApiKey={token_open}")).await.assert_ok().text();
    let other_legacy = other.lines().find(|l| l.starts_with("hls/")).and_then(|l| l.split('/').nth(1)).unwrap().to_owned();
    app.get(format!("/Videos/{id}/hls/{other_legacy}/1.ts?VideoCodec=h264&AllowVideoStreamCopy=false&AudioCodec=aac&ApiKey={token_open}&UserId={}", open.id.simple())).await.assert_ok();
    assert!(calls(&["bound.mkv", "mpegts"]).last().is_some_and(|c| c.contains("-c:v libx264")));
    app.get(format!("/Videos/{id}/hls/{legacy}/2.ts?VideoCodec=h264&AllowVideoStreamCopy=false&AudioCodec=aac&UserId={}", open.id.simple())).await.assert_status(404);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_main_playlist_counts_runtime_ticks_as_jellyfin_does(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let film = film("ticks.mkv", json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 }), json!([])).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let body = app.get(format!("/Videos/{id}/main.m3u8?VideoCodec=h264&AudioCodec=aac&ApiKey={token}")).await.assert_ok().text();
    let lines: Vec<&str> = body.lines().filter(|l| l.starts_with("hls1/main/")).collect();
    let value = |line: &str, key: &str| line.split(key).nth(1).unwrap().split('&').next().unwrap().parse::<i64>().unwrap();
    assert!(lines.len() > 1, "{body}");
    assert_eq!(value(lines[0], "runtimeTicks="), 0);
    assert_eq!(value(lines[1], "runtimeTicks="), value(lines[0], "actualSegmentLengthTicks="));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_video_stream_without_static_is_a_progressive_transcode(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 });
    laravel::storage::disk("media")?.put("progressive.mkv", b"file".to_vec()).await?;
    let film = film_with_video("progressive.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/stream.mkv?VideoCodec=hevc&AudioCodec=aac&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["progressive.mkv", "pipe:1"]).last().is_some_and(|c| c.contains("-c:v libx265") && c.contains("-f matroska") && !c.contains("-f hls")));
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_progressive_stream_carries_the_bytes_ffmpeg_writes(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    laravel::storage::disk("media")?.put("bytes.mkv", b"file".to_vec()).await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 });
    let film = film_with_video("bytes.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let body = app.get(format!("/Videos/{id}/stream.mkv?VideoCodec=hevc&AudioCodec=aac&ApiKey={token}")).await.assert_ok().text();
    assert!(body.contains("progressive-bytes"), "{body}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_video_stream_with_static_is_the_file_and_no_ffmpeg(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 });
    laravel::storage::disk("media")?.put("static.mkv", b"file".to_vec()).await?;
    let film = film_with_video("static.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    let before = calls(&["static.mkv", "pipe:1"]).len();
    app.get(format!("/Videos/{id}/stream.mkv?Static=true&ApiKey={token}")).await.assert_ok();
    assert_eq!(calls(&["static.mkv", "pipe:1"]).len(), before);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn min_segments_makes_the_first_segments_before_the_live_playlist_answers(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    laravel::storage::disk("media")?.put("minimum.mkv", b"file".to_vec()).await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080 });
    let film = film_with_video("minimum.mkv", video).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/live.m3u8?VideoCodec=hevc&ApiKey={token}")).await.assert_ok();
    assert!(calls(&["minimum.mkv", "mpegts"]).is_empty());
    app.get(format!("/Videos/{id}/live.m3u8?VideoCodec=hevc&MinSegments=2&ApiKey={token}")).await.assert_ok();
    assert!(!calls(&["minimum.mkv", "mpegts"]).is_empty());
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn copy_timestamps_keeps_the_burnt_in_subtitles_on_the_file_timeline(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let subtitles = json!([{ "index": 3, "type": "Subtitle", "codec": "ass" }]);
    let film = film("burnts.mkv", json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 }), subtitles).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?VideoCodec=h264&SubtitleStreamIndex=3&SubtitleMethod=Encode&CopyTimestamps=true&ApiKey={token}")).await.assert_ok();
    let call = calls(&["burnts.mkv", "mpegts"]).concat();
    assert!(call.contains("-copyts") && call.contains("-avoid_negative_ts disabled") && call.contains("-start_at_zero"), "{call}");
    Ok(())
}

/// The master playlist of a 4K HEVC film of `source_bit_rate` for a device whose own max is `client_max`, its stream starting at
/// 2.5 Mbit/s.
async fn uhd_master(app: &Application, source_bit_rate: i64, client_max: i64) -> String {
    let user = User::factory().create().await.unwrap();
    let video = json!({ "index": 0, "type": "Video", "codec": "hevc", "width": 3840, "height": 2160, "bit_rate": source_bit_rate });
    let film = film_with_video("uhd.mkv", video).await.unwrap();
    let (id, token) = (film.id.simple(), token(app, &user).await);
    app.get(format!(
        "/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=h264&h264-profile=high&AudioCodec=aac&VideoBitrate=2500000&AudioBitrate=128000&MaxWidth=4096&MaxHeight=4096&ClientMaxBitrate={client_max}&ApiKey={token}"
    ))
    .await
    .assert_ok()
    .text()
}

// A Chromecast with Google TV opens its H.264 decoder at the sizes the master announces, and fails when the ABR later climbs
// to a larger picture mid-stream: every size the stream can reach is announced from the start, each as a variant of its own.
#[laravel::test(app = fake_app)]
async fn every_size_the_stream_can_reach_is_announced(app: Application) -> laravel::Result<()> {
    let master = uhd_master(&app, 30_000_000, 40_000_000).await;
    // The start size comes first: the main line, at 2.5 Mbit/s of H.264 from a 4K HEVC source.
    let first = master.lines().find(|l| l.starts_with("#EXT-X-STREAM-INF")).unwrap();
    assert!(first.contains("RESOLUTION=1280x720") && !first.contains("3840x2160"), "{master}");
    assert!(master.contains("CODECS=\"avc1.640033,mp4a.40.2\",RESOLUTION=3840x2160"), "{master}");
    for size in ["2560x1440", "1920x1080", "1280x720"] {
        assert!(master.contains(&format!("RESOLUTION={size}")), "{size}: {master}");
    }
    let urls: Vec<&str> = master.lines().filter(|l| l.starts_with("main.m3u8?")).collect();
    assert!(urls.len() >= 4 && urls.len() == master.matches("#EXT-X-STREAM-INF").count(), "{master}");
    assert_eq!(urls.iter().collect::<std::collections::HashSet<_>>().len(), urls.len(), "{master}");
    Ok(())
}

// A 4K HEVC source at 6.8 Mbit/s is worth about 12.5 Mbit/s of H.264, and the H.264 table sizes that to 1080p: a compressed
// source does not announce 4K, nor 1440p, which needs more than 13.5 Mbit/s.
#[laravel::test(app = fake_app)]
async fn a_compressed_4k_source_climbs_to_1440p_not_to_4k(app: Application) -> laravel::Result<()> {
    // Its H.264 equal-quality ceiling, some 12.5 Mbit/s, is past 1440p's 10 Mbit/s and short of 4K's 17.5.
    let master = uhd_master(&app, 6_800_000, 100_000_000).await;
    assert!(master.contains("CODECS=\"avc1.640033,mp4a.40.2\",RESOLUTION=2560x1440"), "{master}");
    assert!(!master.contains("3840x2160"), "{master}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_capped_client_gets_no_size_above_its_cap(app: Application) -> laravel::Result<()> {
    let master = uhd_master(&app, 6_800_000, 4_000_000).await;
    assert!(!master.contains("2560x1440") && !master.contains("3840x2160") && !master.contains("640033"), "{master}");
    assert!(master.contains("RESOLUTION=1280x720"), "{master}");
    Ok(())
}

// A URL's rate may be a stall cap PlaybackInfo lowered: a device that asked for no max of its own still climbs past it.
#[laravel::test(app = fake_app)]
async fn a_device_without_a_max_climbs_past_the_url_rate(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let video = json!({ "index": 0, "type": "Video", "codec": "hevc", "width": 3840, "height": 2160, "bit_rate": 30_000_000 });
    let film = film_with_video("uhd-capped.mkv", video).await?;
    let (id, token) = (film.id.simple(), token(&app, &user).await);
    let master = app
        .get(format!(
            "/Videos/{id}/master.m3u8?MediaSourceId={id}&VideoCodec=h264&h264-profile=high&AudioCodec=aac&VideoBitrate=1000000&AudioBitrate=128000&MaxWidth=4096&MaxHeight=4096&ApiKey={token}"
        ))
        .await
        .assert_ok()
        .text();
    // The URL asks 1 Mbit/s, a picture 854 pixels wide: the ladder announces the sizes the player's default maximum reaches.
    assert!(master.contains("RESOLUTION=1920x1080"), "{master}");
    Ok(())
}
