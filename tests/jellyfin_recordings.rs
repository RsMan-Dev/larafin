use std::time::Duration;

use app::jellyfin::live_tv::{guide, recorder};
use app::models::{Channel, Program, Timer, TunerHost, User};
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

/// A fake ffmpeg that writes its last argument, the output file, and nothing else.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-recordings-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    std::fs::write(&script, "#!/bin/sh\nfor a in \"$@\"; do out=\"$a\"; done\necho recorded > \"$out\"\n").unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("FFMPEG", script.display().to_string()), ("MEDIA_ROOT", dir.display().to_string())]).create()
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// A channel of an M3U tuner, with the programmes given as (title, start) of one hour each.
async fn channel(programs: &[(&str, &str)]) -> laravel::Result<Channel> {
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News One".to_owned(), number: None, logo: None, group_title: None }).await?;
    for (title, start) in programs {
        let start: Timestamp = start.parse()?;
        let end = Timestamp::from_second(start.as_second() + 3600)?;
        create!(Program { channel_id: channel.id, title: title.to_string(), episode_title: None, overview: None, start_date: start, end_date: end, categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false }).await?;
    }
    Ok(channel)
}

#[laravel::test]
async fn an_admin_books_and_cancels_a_timer(app: Application) -> laravel::Result<()> {
    let playlist = "#EXTM3U\n#EXTINF:-1 tvg-id=\"news.1\",News One\nhttps://tuner.test/stream/1\n";
    let _http = client::fake().with("tuner.test/lineup.m3u*", client::response().body(playlist.as_bytes().to_vec())).prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    app.post("/LiveTv/TunerHosts").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    guide::refresh().await?;
    let channel = app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json()["Items"][0]["Id"].as_str().unwrap().to_owned();

    let body = json!({ "ChannelId": channel, "StartDate": "2099-01-01T18:00:00Z", "EndDate": "2099-01-01T19:00:00Z", "PrePaddingSeconds": 60, "PostPaddingSeconds": 120 });
    app.post("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).json(body.clone()).await.assert_forbidden();
    app.post("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_ok();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 1, "{timers}");
    assert_eq!(timers["Items"][0]["Status"], "New", "{timers}");
    let id = timers["Items"][0]["Id"].as_str().unwrap().to_owned();

    app.delete(format!("/LiveTv/Timers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let timer = app.get(format!("/LiveTv/Timers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timer["Status"], "Cancelled", "{timer}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_books_each_programme_to_come_once(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z"), ("Evening", "2099-01-02T18:00:00Z"), ("Morning", "2099-01-01T06:00:00Z")]).await?;
    let body = json!({ "Name": "Evening", "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordNewOnly": false, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body.clone()).await.assert_ok();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 2, "{timers}");
    assert!(timers["Items"].as_array().unwrap().iter().all(|t| t["Name"] == "Evening"), "{timers}");

    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_ok();
    app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 2);

    let series = app.get("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let id = series["Items"][0]["Id"].as_str().unwrap().to_owned();
    let start = Timestamp::from_second(0)?;
    create!(app::models::Recording { timer_id: None, series_timer_id: Some(id.parse::<laravel::str::Uuid>()?), channel_id: Some(channel.id), name: "Evening".to_owned(), episode_title: None, overview: None, path: "recordings/e.ts".to_owned(), start_date: start, end_date: start, status: "Completed".to_owned() }).await?;
    app.get("/LiveTv/Recordings/Series").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Id", id.as_str());
    app.delete(format!("/LiveTv/SeriesTimers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert_eq!(Timer::query().filter(Timer::status.eq("Cancelled")).count().await?, 2);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_recorder_writes_a_due_timer_and_its_recording_is_listed_and_deleted(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News One".to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;

    recorder::tick().await?;
    let recordings = app.get("/LiveTv/Recordings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(recordings["TotalRecordCount"], 1, "{recordings}");
    let id = recordings["Items"][0]["Id"].as_str().unwrap().to_owned();
    let mut completed = false;
    for _ in 0..200 {
        recorder::tick().await?;
        completed = app.get(format!("/LiveTv/Recordings/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.json()["Status"] == "Completed";
        if completed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(completed, "the fake ffmpeg never finished");

    let folders = app.get("/LiveTv/Recordings/Folders").header("authorization", format!("MediaBrowser Token=\"{}\"", &t)).await.assert_ok().json();
    assert_eq!(folders["TotalRecordCount"], 1, "{folders}");
    assert_eq!(folders["Items"].as_array().unwrap().len(), 1, "{folders}");
    let dir = std::env::temp_dir().join("larafin-recordings-test/recordings");
    assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
    app.delete(format!("/LiveTv/Recordings/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert_eq!(std::fs::read_dir(&dir)?.count(), 0);
    app.get("/LiveTv/Recordings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn timer_defaults_come_from_the_programme(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z")]).await?;
    let program = Program::first_where(Program::channel_id.eq(channel.id)).await?.unwrap();
    let defaults = app.get(format!("/LiveTv/Timers/Defaults?ProgramId={}", program.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(defaults["Name"], "Evening", "{defaults}");
    assert_eq!(defaults["StartDate"], "2099-01-01T18:00:00Z", "{defaults}");
    assert_eq!(defaults["EndDate"], "2099-01-01T19:00:00Z", "{defaults}");
    assert_eq!(defaults["PrePaddingSeconds"], 0, "{defaults}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_books_only_its_days(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Late", "2099-01-01T12:00:00Z"), ("Late", "2099-01-02T12:00:00Z")]).await?;
    let body = json!({ "Name": "Late", "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordNewOnly": false, "Days": ["Friday"], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_ok();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 1, "{timers}");
    assert_eq!(timers["Items"][0]["StartDate"], "2099-01-02T12:00:00Z", "{timers}");
    Ok(())
}

#[laravel::test]
async fn a_timer_left_recording_by_a_restart_is_closed(app: Application) -> laravel::Result<()> {
    let _ = app;
    let channel = channel(&[]).await?;
    let start: Timestamp = "2020-01-01T18:00:00Z".parse()?;
    let timer = create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News One".to_owned(), start_date: start, end_date: start, pre_padding_seconds: 0, post_padding_seconds: 0, status: "InProgress".to_owned() }).await?;
    create!(app::models::Recording { timer_id: Some(timer.id), series_timer_id: None, channel_id: Some(channel.id), name: "News One".to_owned(), episode_title: None, overview: None, path: "recordings/x.ts".to_owned(), start_date: start, end_date: start, status: "InProgress".to_owned() }).await?;
    recorder::tick().await?;
    assert_eq!(Timer::find(timer.id).await?.unwrap().status, "Completed");
    Ok(())
}

#[laravel::test]
async fn an_unknown_timer_is_a_200_null_and_an_empty_guide_still_has_a_window(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let timer = app.get("/LiveTv/Timers/00000000000000000000000000000001").header("authorization", format!("MediaBrowser Token=\"{}\"", &t)).await.assert_ok().json();
    assert!(timer.is_null(), "{timer}");
    let info = app.get("/LiveTv/GuideInfo").header("authorization", format!("MediaBrowser Token=\"{}\"", &t)).await.assert_ok().json();
    assert!(info["StartDate"].is_string() && info["EndDate"].is_string(), "{info}");
    Ok(())
}
