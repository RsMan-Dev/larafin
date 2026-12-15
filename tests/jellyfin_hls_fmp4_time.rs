//! The fMP4 segments of a copied HEVC video with B-frames, cut by a real ffmpeg: no negative `tfdt` (Safari drops the video
//! of a stream whose first segment has one) and audio and video still aligned in the first two segments.
//! Skipped when no ffmpeg with libx265 is found: `REAL_FFMPEG`, else `ffmpeg` in the PATH (`ffprobe` beside it).

use app::models::{Item, Library, Stored, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg() -> String {
    std::env::var("REAL_FFMPEG").unwrap_or_else(|_| "ffmpeg".into())
}

fn ffprobe() -> String {
    Path::new(&ffmpeg()).with_file_name("ffprobe").display().to_string()
}

fn dir() -> PathBuf {
    std::env::temp_dir().join("larafin-hls-fmp4-time")
}

/// A 14 s MKV: 10-bit HEVC with B-frames and a key frame every 2 s, HDR10 signalled, then AC-3 5.1; false when ffmpeg cannot.
fn source() -> bool {
    let (dir, args) = (dir(), "keyint=48:min-keyint=48:bframes=3:open-gop=0:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("transcodes")).unwrap();
    Command::new(ffmpeg())
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=24:duration=14"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=14", "-c:v", "libx265", "-pix_fmt", "yuv420p10le"])
        .args(["-preset", "ultrafast", "-x265-params", &format!("{args}:log-level=error"), "-c:a", "ac3", "-ac", "6"])
        .arg(dir.join("bframes.mkv"))
        .status()
        .is_ok_and(|s| s.success())
}

fn real_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("FFMPEG", ffmpeg()),
            ("FFPROBE", ffprobe()),
            ("MEDIA_ROOT", dir().display().to_string()),
            ("TRANSCODE_DIR", dir().join("transcodes").display().to_string()),
        ])
        .create()
}

/// Every `tfdt` of the boxes in `bytes`, as signed 64-bit values (a negative time is written as a huge unsigned one).
fn tfdts(bytes: &[u8]) -> Vec<i64> {
    bytes
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"tfdt")
        .map(|(at, _)| match bytes[at + 4] {
            1 => i64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()),
            _ => i64::from(i32::from_be_bytes(bytes[at + 8..at + 12].try_into().unwrap())),
        })
        .collect()
}

/// The first presentation time of the video and of the audio of an fMP4 `header` followed by a `segment`.
fn first_times(header: &[u8], segment: &[u8]) -> (f64, f64) {
    let at = segment.windows(4).position(|w| w == b"moof").unwrap() - 4;
    let file = dir().join("probe.mp4");
    std::fs::write(&file, [header, &segment[at..]].concat()).unwrap();
    let out = Command::new(ffprobe())
        .args(["-v", "error", "-show_entries", "packet=stream_index,pts_time", "-of", "csv=p=0"])
        .arg(&file)
        .output()
        .unwrap();
    let mut first = [f64::MAX; 2];
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let (index, pts) = line.split_once(',').unwrap();
        let slot = &mut first[index.parse::<usize>().unwrap()];
        *slot = slot.min(pts.parse().unwrap());
    }
    (first[0], first[1])
}

/// The files of the runs under `root`, named `name`.
fn runs(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    for run in std::fs::read_dir(root).unwrap().flatten() {
        let file = run.path().join(name);
        if file.is_file() {
            found.push(file);
        }
    }
    found
}

#[laravel::test(app = real_app)]
async fn a_copied_hevc_with_b_frames_has_no_negative_tfdt_and_stays_in_sync(app: Application) -> laravel::Result<()> {
    if !source() {
        eprintln!("no ffmpeg with libx265: skipped");
        return Ok(());
    }
    let _local = laravel::storage::fake("local")?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let streams = vec![
        json!({ "index": 0, "type": "Video", "codec": "hevc", "width": 320, "height": 180, "bit_rate": 2_000_000 }),
        json!({ "index": 1, "type": "Audio", "codec": "ac3", "channels": 6 }),
    ];
    let mut film = create!(Item {
        library_id: library.id,
        kind: "Movie",
        name: "Film",
        sort_name: "Film",
        runtime_seconds: 14,
        path: "bframes.mkv"
    })
    .await?;
    film.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": streams })).unwrap())
        .await?;
    let user = User::factory().create().await?;
    let auth = format!(r#"MediaBrowser Client="Test", Device="Box", DeviceId="{}", Version="1""#, user.id.simple());
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    let id = film.id.simple().to_string();
    let query = format!("VideoCodec=hevc&AudioCodec=copy&SegmentContainer=mp4&ApiKey={token}");
    for n in [0, 1] {
        app.get(format!("/Videos/{id}/hls1/main/{n}.mp4?{query}")).await.assert_ok();
    }
    let files = runs(&dir().join("transcodes"), "0.mp4");
    assert_eq!(files.len(), 1, "one run from the start");
    let (first, second) = (std::fs::read(&files[0]).unwrap(), std::fs::read(files[0].with_file_name("1.mp4")).unwrap());
    assert!(tfdts(&first).iter().all(|t| *t >= 0), "negative tfdt in segment 0: {:?}", tfdts(&first));
    let header = &first[..first.windows(4).position(|w| w == b"moof").unwrap() - 4];
    // Both segments put the audio within one AC-3 frame (32 ms) of the video, as the source does.
    for segment in [&first, &second] {
        let (video, audio) = first_times(header, segment);
        assert!((video - audio).abs() < 0.05, "video {video} audio {audio}");
    }
    Ok(())
}
