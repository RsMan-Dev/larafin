use app::models::{Item, Library, User, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A fake ffmpeg that logs its arguments on each call, and writes a file to each subtitle output it gets.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-hls-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    let body = format!("#!/bin/sh\necho \"$*\" >> '{}'\nfor a in \"$@\"; do case \"$a\" in *.vtt) echo sub > \"$a\";; esac; done\necho segment\n", dir.join("calls").display());
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("FFMPEG", script.display().to_string()), ("MEDIA_ROOT", dir.display().to_string())]).create()
}

/// Calls logged so far whose arguments contain `marker`: `mpegts` for segments, `webvtt` for subtitles.
fn calls(marker: &str) -> usize {
    std::fs::read_to_string(std::env::temp_dir().join("larafin-hls-test/calls")).map_or(0, |s| s.lines().filter(|l| l.contains(marker)).count())
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn segments_and_text_tracks_are_encoded_once(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }, { "index": 1, "type": "Audio" },
        { "index": 2, "type": "Subtitle", "codec": "subrip" }, { "index": 3, "type": "Subtitle", "codec": "ass" }] });
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100, path: "film.mkv", media: Some(serde_json::from_value::<Stored>(media).unwrap()) }).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Videos/{id}/hls1/main/0.ts?api_key={token}")).await.assert_ok();
    app.get(format!("/Videos/{id}/hls1/main/0.ts?api_key={token}")).await.assert_ok();
    assert_eq!(calls("mpegts"), 1);
    app.get(format!("/Videos/{id}/{id}/Subtitles/2/0/Stream.vtt?api_key={token}")).await.assert_ok();
    assert_eq!(calls("webvtt"), 1);
    app.get(format!("/Videos/{id}/{id}/Subtitles/3/0/Stream.vtt?api_key={token}")).await.assert_ok();
    assert_eq!(calls("webvtt"), 1);
    assert_eq!(calls("mpegts"), 1);
    Ok(())
}
