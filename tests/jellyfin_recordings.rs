use std::time::Duration;

use app::jellyfin::live_tv::{guide, recorder};
use app::models::{Channel, Item, Program, Recording, SeriesTimer, Timer, TunerHost, User, UserPolicy};
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

/// A fake ffmpeg that writes its last argument, the output file, and nothing else.
fn fake_app() -> Application {
    app_with("#!/bin/sh\nfor a in \"$@\"; do out=\"$a\"; done\necho recorded > \"$out\"\n")
}

/// A fake ffmpeg that fails at once, writing nothing.
fn failing_app() -> Application {
    app_with("#!/bin/sh\nexit 1\n")
}

fn app_with(ffmpeg: &str) -> Application {
    app_with_probe(ffmpeg, None)
}

/// A fake ffmpeg that writes its output after a moment, and a fake ffprobe that knows a 12 s clip once the file has bytes.
fn probing_app() -> Application {
    let ffprobe = "#!/bin/sh\nfor a in \"$@\"; do f=\"$a\"; done\n[ -s \"$f\" ] || exit 1\necho '{\"streams\":[{\"index\":0,\"codec_type\":\"video\",\"codec_name\":\"h264\",\"width\":640,\"height\":360}],\"format\":{\"duration\":\"12.000000\",\"format_name\":\"mpegts\"}}'\n";
    app_with_probe("#!/bin/sh\nfor a in \"$@\"; do out=\"$a\"; done\n: > \"$out\"\nsleep 0.3\necho recorded > \"$out\"\n", Some(ffprobe))
}

fn app_with_probe(ffmpeg: &str, ffprobe: Option<&str>) -> Application {
    // One folder per test: the tests run at the same time.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("larafin-recordings-test-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    std::fs::write(&script, ffmpeg).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut envs = vec![("FFMPEG", script.display().to_string()), ("MEDIA_ROOT", dir.display().to_string())];
    if let Some(ffprobe) = ffprobe {
        let probe = dir.join("ffprobe");
        std::fs::write(&probe, ffprobe).unwrap();
        std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        envs.push(("FFPROBE", probe.display().to_string()));
    }
    app::testing::configure().with_envs(envs).create()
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
    app.post("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 1, "{timers}");
    assert_eq!(timers["Items"][0]["Status"], "New", "{timers}");
    let id = timers["Items"][0]["Id"].as_str().unwrap().to_owned();

    app.delete(format!("/LiveTv/Timers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    // As Jellyfin's CancelTimerInternal, a timer outside a series is deleted.
    let timer = app.get(format!("/LiveTv/Timers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(timer.is_null(), "{timer}");
    app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn cancelling_a_series_timer_keeps_it_cancelled_and_the_lists_are_not_paged(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z"), ("Evening", "2099-01-02T18:00:00Z"), ("Morning", "2099-01-01T06:00:00Z")]).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    let body = |name: &str| json!({ "Name": name, "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordNewOnly": false, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0, "EndDate": "2099-01-01T19:00:00Z" });
    app.post("/LiveTv/SeriesTimers").header("authorization", auth.clone()).json(body("Evening")).await.assert_no_content();
    app.post("/LiveTv/SeriesTimers").header("authorization", auth.clone()).json(body("Afternoon")).await.assert_no_content();

    // Jellyfin takes no paging on either list: startIndex and limit are ignored.
    let timers = app.get("/LiveTv/Timers?startIndex=1&limit=1").header("authorization", auth.clone()).await.assert_ok().json();
    assert_eq!((timers["TotalRecordCount"].as_u64(), timers["Items"].as_array().map(Vec::len)), (Some(2), Some(2)), "{timers}");
    let id = timers["Items"][0]["Id"].as_str().unwrap().to_owned();
    app.delete(format!("/LiveTv/Timers/{id}")).header("authorization", auth.clone()).await.assert_no_content();
    // A timer of a series stays, cancelled, so that the series does not book it again.
    app.get(format!("/LiveTv/Timers/{id}")).header("authorization", auth.clone()).await.assert_ok().assert_json_path("Status", "Cancelled");

    let asc = app.get("/LiveTv/SeriesTimers?sortBy=Name&sortOrder=Ascending").header("authorization", auth.clone()).await.assert_ok().json();
    assert_eq!(asc["Items"][0]["Name"], "Afternoon", "{asc}");
    let desc = app.get("/LiveTv/SeriesTimers?sortBy=Name&sortOrder=Descending&limit=1").header("authorization", auth).await.assert_ok().json();
    assert_eq!((desc["TotalRecordCount"].as_u64(), desc["Items"][0]["Name"].as_str()), (Some(2), Some("Evening")), "{desc}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_books_each_programme_to_come_once(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z"), ("Evening", "2099-01-02T18:00:00Z"), ("Morning", "2099-01-01T06:00:00Z")]).await?;
    let body = json!({ "Name": "Evening", "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordNewOnly": false, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0, "EndDate": "2099-01-01T19:00:00Z" });
    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body.clone()).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 2, "{timers}");
    assert!(timers["Items"].as_array().unwrap().iter().all(|t| t["Name"] == "Evening"), "{timers}");
    let programs = app.get("/LiveTv/Programs").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let marked: Vec<(bool, bool)> = programs["Items"].as_array().unwrap().iter().map(|p| (p["TimerId"].is_string(), p["SeriesTimerId"].is_string())).collect();
    assert_eq!(marked, [(false, false), (true, true), (true, true)], "{programs}");
    let id = programs["Items"][1]["Id"].as_str().unwrap();
    let one = app.get(format!("/LiveTv/Programs/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((one["MediaType"].as_str(), one["ChannelName"].as_str(), programs["Items"][1]["MediaType"].as_str()), (Some("Video"), Some("News One"), Some("Unknown")), "{one}");

    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body.clone()).await.assert_no_content();
    app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 2);

    let series = app.get("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let id = series["Items"][0]["Id"].as_str().unwrap().to_owned();
    assert_eq!((series["Items"][0]["ChannelName"].as_str(), series["Items"][0]["EndDate"].as_str()), (Some("News One"), Some("2099-01-01T19:00:00.0000000Z")), "{series}");
    assert!(series["Items"][0].get("ProgramId").is_none(), "{series}");
    // Obsolete in Jellyfin: always empty.
    app.get("/LiveTv/Recordings/Series").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    app.get("/LiveTv/Recordings/Groups/00000000000000000000000000000001").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();
    app.delete(format!("/LiveTv/SeriesTimers/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert_eq!(Timer::query().filter(Timer::status.eq("Cancelled")).count().await?, 2);
    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_no_content();
    app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn the_recorder_writes_a_due_timer_and_its_recording_is_listed_and_deleted(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let timer = create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News One".to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;

    recorder::tick().await?;
    // The recording in progress streams from its file, to a token only.
    let live = format!("/LiveTv/LiveRecordings/{}/stream", timer.id.simple());
    app.get(&live).await.assert_status(401);
    app.get(format!("{live}?ApiKey={t}")).await.assert_ok().assert_header("content-type", "video/mp2t").assert_see("recorded");
    let recordings = app.get("/LiveTv/Recordings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(recordings["TotalRecordCount"], 1, "{recordings}");
    assert_eq!(recordings["Items"][0]["Type"], "Recording", "{recordings}");
    let id = recordings["Items"][0]["Id"].as_str().unwrap().to_owned();
    app.get("/LiveTv/Recordings?IsInProgress=true").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    finish_recording().await?;
    app.get("/LiveTv/Recordings?IsInProgress=true").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("Name", "News One");

    let folders = app.get("/LiveTv/Recordings/Folders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(folders["TotalRecordCount"], 1, "{folders}");
    assert_eq!(folders["Items"][0]["Name"], "Recordings", "{folders}");
    assert!(folders["Items"][0].get("CollectionType").is_none(), "{folders}");
    let dir = app::models::disk_file("media", "recordings")?;
    assert_eq!(std::fs::read_dir(dir.join("News One"))?.count(), 2, "the recording and its NFO");
    // As Jellyfin's DeleteRecording: any item goes from the library, and its file stays on disk.
    let films = create!(app::models::Library { name: "Films", kind: "movies", paths: db::Json(vec!["/media/films".into()]) }).await?;
    let film = create!(Item { library_id: films.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    app.delete(format!("/LiveTv/Recordings/{}", film.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert!(Item::find(film.id).await?.is_none());
    app.delete(format!("/LiveTv/Recordings/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert_eq!(std::fs::read_dir(dir.join("News One"))?.count(), 2, "the file stays on disk");
    app.get("/LiveTv/Recordings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test(app = probing_app)]
async fn a_finished_recording_is_probed_again_for_its_runtime(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News Two".to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;

    recorder::tick().await?;
    let recordings = app.get("/LiveTv/Recordings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let id = recordings["Items"][0]["Id"].as_str().unwrap().to_owned();
    finish_recording().await?;
    let item = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(item["RunTimeTicks"], 120_000_000, "{item}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn an_episode_being_recorded_is_listed_and_shown_as_a_recording(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let end: Timestamp = "2099-01-01T19:00:00Z".parse()?;
    let program = create!(Program { channel_id: channel.id, title: "Feuilleton".to_owned(), episode_title: Some("Épisode 2".to_owned()), overview: None, start_date: start, end_date: end, categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false, season_number: Some(1), episode_number: Some(2) }).await?;
    let timer = create!(Timer { channel_id: channel.id, program_id: Some(program.id), series_timer_id: None, name: "Feuilleton".to_owned(), start_date: start, end_date: end, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    recorder::tick().await?;

    let list = app.get("/LiveTv/Recordings").header("authorization", &auth).await.assert_ok().json();
    let id = list["Items"][0]["Id"].as_str().unwrap().to_owned();
    let detail = app.get(format!("/LiveTv/Recordings/{id}")).header("authorization", &auth).await.assert_ok().json();
    for shown in [&list["Items"][0], &detail] {
        assert_eq!(shown["Type"], "Recording", "{shown}");
        assert_eq!(shown["Status"], "InProgress", "{shown}");
        assert_eq!(shown["Name"], "Feuilleton", "{shown}");
        assert_eq!(shown["EpisodeTitle"], "Épisode 2", "{shown}");
        assert_eq!(shown["SeriesName"], "Feuilleton", "{shown}");
        assert_eq!(shown["IsSeries"], true, "{shown}");
        assert_eq!(shown["IsMovie"], false, "{shown}");
        assert_eq!(shown["TimerId"], timer.id.simple().to_string(), "{shown}");
        assert_eq!(shown["ChannelName"], "News One", "{shown}");
        assert_eq!(shown["CanDownload"], false, "{shown}");
        assert_eq!(shown["CompletionPercentage"], 0, "{shown}");
        assert!(shown["StartDate"].as_str().unwrap().ends_with(".0000000Z"), "{shown}");
        assert!(shown.get("RunTimeTicks").is_none(), "{shown}");
        assert!(shown["SeriesId"].is_string() && shown["SeasonName"].is_string(), "{shown}");
    }
    // The detail is the whole item, as Jellyfin's, and any item route shows the recording.
    assert!(detail["MediaSources"].is_array() && detail["Path"].is_string(), "{detail}");
    let item = app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(item["Type"], "Recording", "{item}");
    finish_recording().await?;
    Ok(())
}

/// Ticks the recorder until the fake ffmpeg has exited and no timer is recording.
async fn finish_recording() -> laravel::Result<()> {
    for _ in 0..200 {
        recorder::tick().await?;
        if Timer::query().filter(Timer::status.eq("InProgress")).count().await? == 0 {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the fake ffmpeg never finished");
}

#[laravel::test(app = fake_app)]
async fn an_episode_is_recorded_in_its_series_folder_with_subfolders(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/System/Configuration/livetv").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "EnableRecordingSubfolders": true })).await.assert_no_content();
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let end: Timestamp = "2099-01-01T19:00:00Z".parse()?;
    let program = create!(Program { channel_id: channel.id, title: "Evening".to_owned(), episode_title: Some("Pilot".to_owned()), overview: Some("First".to_owned()), start_date: start, end_date: end, categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false, season_number: Some(1), episode_number: Some(2) }).await?;
    create!(Timer { channel_id: channel.id, program_id: Some(program.id), series_timer_id: None, name: "Evening".to_owned(), start_date: start, end_date: end, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    recorder::tick().await?;
    finish_recording().await?;

    let file = app::models::disk_file("media", "recordings/Series/Evening/Season 1/Evening S01E02 Pilot.ts")?;
    assert!(file.is_file(), "{}", file.display());
    let recordings = app.get("/LiveTv/Recordings?IsSeries=true").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(recordings["TotalRecordCount"], 1, "{recordings}");
    assert_eq!(recordings["Items"][0]["Type"], "Episode", "{recordings}");
    assert_eq!(recordings["Items"][0]["Name"], "Pilot", "{recordings}");
    assert_eq!(recordings["Items"][0]["SeriesName"], "Evening", "{recordings}");
    app.get("/LiveTv/Recordings?IsMovie=true").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn the_live_tv_view_shows_once_a_tuner_exists_for_users_with_access(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let views = |app: &Application| app.get("/UserViews").header("authorization", format!("MediaBrowser Token=\"{}\"", t));
    assert_eq!(views(&app).await.assert_ok().json()["TotalRecordCount"], 0);
    channel(&[]).await?;
    let found = views(&app).await.assert_ok().json();
    assert_eq!(found["Items"][0]["CollectionType"], "livetv", "{found}");
    assert_eq!(found["Items"][0]["Name"], "Live TV", "{found}");
    let id = found["Items"][0]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("CollectionType", "livetv");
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
    assert_eq!(defaults["StartDate"], "2099-01-01T18:00:00.0000000Z", "{defaults}");
    assert_eq!(defaults["EndDate"], "2099-01-01T19:00:00.0000000Z", "{defaults}");
    assert_eq!(defaults["PrePaddingSeconds"], 0, "{defaults}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_books_only_its_days(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let channel = channel(&[("Late", "2099-01-01T12:00:00Z"), ("Late", "2099-01-02T12:00:00Z")]).await?;
    let body = json!({ "Name": "Late", "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordNewOnly": false, "Days": ["Friday"], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    app.post("/LiveTv/SeriesTimers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(body).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 1, "{timers}");
    assert_eq!(timers["Items"][0]["StartDate"], "2099-01-02T12:00:00.0000000Z", "{timers}");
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
    let timer = app.get("/LiveTv/Timers/00000000000000000000000000000001").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(timer.is_null(), "{timer}");
    let info = app.get("/LiveTv/GuideInfo").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(info["StartDate"].is_string() && info["EndDate"].is_string(), "{info}");
    Ok(())
}

#[laravel::test]
async fn a_programme_is_booked_once_and_again_once_cancelled(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z")]).await?;
    let program = Program::first_where(Program::channel_id.eq(channel.id)).await?.unwrap();
    create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "Old".to_owned(), start_date: "2099-01-02T18:00:00Z".parse::<Timestamp>()?, end_date: "2099-01-02T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "Completed".to_owned() }).await?;
    let body = json!({ "ChannelId": channel.id.simple().to_string(), "ProgramId": program.id.simple().to_string(), "StartDate": "2099-01-01T18:00:00Z", "EndDate": "2099-01-01T19:00:00Z", "PrePaddingSeconds": 0, "PostPaddingSeconds": 0 });

    app.post("/LiveTv/Timers").header("authorization", &t).json(body.clone()).await.assert_no_content();
    let timer = app.get("/LiveTv/Timers").header("authorization", &t).await.assert_ok().json()["Items"][0].clone();
    assert_eq!(timer["Type"], "Timer", "{timer}");
    assert_eq!(timer["ChannelName"], "News One", "{timer}");
    assert_eq!(timer["RunTimeTicks"], 36000000000i64, "{timer}");
    assert_eq!(timer["ProgramInfo"]["Name"], "Evening", "{timer}");
    assert_eq!(timer["ProgramInfo"]["TimerId"], timer["Id"], "{timer}");
    app.post("/LiveTv/Timers").header("authorization", &t).json(body.clone()).await.assert_status(400);

    let timers = app.get("/LiveTv/Timers").header("authorization", &t).await.assert_ok().json();
    assert_eq!(timers["TotalRecordCount"], 1, "the completed timer is left out: {timers}");
    app.get("/LiveTv/Timers?IsActive=true").header("authorization", &t).await.assert_ok().assert_json_path("TotalRecordCount", 0);

    app.delete(format!("/LiveTv/Timers/{}", timer["Id"].as_str().unwrap())).header("authorization", &t).await.assert_no_content();
    app.post("/LiveTv/Timers").header("authorization", &t).json(body).await.assert_no_content();
    // The deleted timer is gone: booking the programme again makes a new one.
    let again = app.get("/LiveTv/Timers").header("authorization", &t).await.assert_ok().json()["Items"][0].clone();
    assert_eq!(again["Status"], "New", "{again}");
    let timer = again;
    let edit = json!({ "ChannelId": channel.id.simple().to_string(), "Name": "Renamed", "StartDate": "2099-01-01T18:00:00Z", "EndDate": "2099-01-01T19:00:00Z", "PrePaddingSeconds": 90, "PostPaddingSeconds": 0 });
    app.post(format!("/LiveTv/Timers/{}", timer["Id"].as_str().unwrap())).header("authorization", &t).json(edit).await.assert_no_content();
    let edited = app.get(format!("/LiveTv/Timers/{}", timer["Id"].as_str().unwrap())).header("authorization", &t).await.assert_ok().json();
    assert_eq!((edited["Name"].as_str(), edited["PrePaddingSeconds"].as_i64()), (Some("Evening"), Some(90)), "only the paddings change: {edited}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn timer_defaults_without_a_programme_are_every_day_with_the_padding_of_the_options(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post("/System/Configuration/livetv").header("authorization", &t).json(json!({ "PrePaddingSeconds": 30 })).await.assert_no_content();
    let defaults = app.get("/LiveTv/Timers/Defaults").header("authorization", &t).await.assert_ok().json();
    assert_eq!(defaults["DayPattern"], "Daily", "{defaults}");
    assert_eq!(defaults["RecordAnyTime"], true, "{defaults}");
    assert_eq!(defaults["PrePaddingSeconds"], 30, "{defaults}");
    // As Jellyfin writes a rule without an external id or programme.
    assert_eq!((&defaults["Id"], &defaults["ServiceName"], &defaults["ChannelId"]), (&json!("eb075d6a62e2edc6b764a304633d33c0"), &json!("Emby"), &json!("00000000000000000000000000000000")), "{defaults}");
    assert_eq!((&defaults["StartDate"], &defaults["EndDate"], &defaults["IsPrePaddingRequired"], defaults.get("Name")), (&json!("0001-01-01T00:00:00.0000000Z"), &json!("0001-01-01T00:00:00.0000000Z"), &json!(false), None), "{defaults}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_at_a_set_time_books_only_that_time(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z"), ("Evening", "2099-01-01T06:00:00Z")]).await?;
    let body = json!({ "Name": "Evening", "ChannelId": channel.id.simple().to_string(), "RecordAnyChannel": false, "RecordAnyTime": false, "RecordNewOnly": false, "SkipEpisodesInLibrary": false, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0, "StartDate": "2099-01-01T18:00:00Z" });
    app.post("/LiveTv/SeriesTimers").header("authorization", &t).json(body).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", &t).await.assert_ok().json();
    // Jellyfin lists the other time as a cancelled timer.
    let times: Vec<(&str, &str)> = timers["Items"].as_array().unwrap().iter().map(|x| (x["StartDate"].as_str().unwrap(), x["Status"].as_str().unwrap())).collect();
    assert_eq!(times, [("2099-01-01T06:00:00.0000000Z", "Cancelled"), ("2099-01-01T18:00:00.0000000Z", "New")], "{timers}");
    Ok(())
}

#[laravel::test]
async fn a_favorite_channel_is_marked_and_filtered(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let id = channel(&[]).await?.id.simple().to_string();
    app.post(format!("/UserFavoriteItems/{id}")).header("authorization", &t).await.assert_ok().assert_json_path("IsFavorite", true);
    let favorites = app.get("/LiveTv/Channels?IsFavorite=true").header("authorization", &t).await.assert_ok().json();
    assert_eq!(favorites["TotalRecordCount"], 1, "{favorites}");
    assert_eq!(favorites["Items"][0]["UserData"]["IsFavorite"], true, "{favorites}");
    app.get("/LiveTv/Channels?IsFavorite=false").header("authorization", &t).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_tuner_records_no_more_channels_than_it_has_tuners(_app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let first = channel(&[]).await?;
    let second = create!(Channel { tuner_host_id: first.tuner_host_id, stream_url: "https://tuner.test/stream/2".to_owned(), tvg_id: None, guide_id: None, name: "Sport One".to_owned(), number: None, logo: None, group_title: None }).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    for (channel, name) in [(&first, "News One"), (&second, "Sport One")] {
        create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: name.to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    }
    recorder::tick().await?;
    let mut statuses: Vec<String> = Timer::query().pluck(Timer::status).await?;
    statuses.sort();
    assert_eq!(statuses, ["InProgress", "New"]);
    finish_recording().await
}

#[laravel::test(app = failing_app)]
async fn a_failed_recording_is_tried_again_a_minute_later_and_its_empty_file_dropped(_app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let timer = create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News One".to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 30, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    recorder::tick().await?;
    finish_recording().await?;
    let timer = Timer::find(timer.id).await?.unwrap();
    assert_eq!((timer.status.as_str(), timer.retry_count, timer.pre_padding_seconds), ("New", 1, 0));
    assert!(timer.start_date.as_second() > laravel::now().timestamp().as_second() + 30, "{}", timer.start_date);
    assert_eq!(Recording::query().count().await?, 0);
    assert_eq!(Item::query().filter(Item::kind.eq("Movie")).count().await?, 0);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_recording_gets_a_nfo_and_the_guide_image_so_its_genres_filter_it(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[]).await?;
    let art = app::models::disk_file("media", "art/cup.png")?;
    std::fs::create_dir_all(art.parent().unwrap())?;
    image::RgbImage::new(4, 2).save(&art).unwrap();
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let end: Timestamp = "2099-01-01T19:00:00Z".parse()?;
    let program = create!(Program { channel_id: channel.id, title: "Cup".to_owned(), episode_title: None, overview: Some("<b>Big</b> match".to_owned()), start_date: start, end_date: end, categories: db::Json(vec!["Football".to_owned()]), is_movie: false, is_series: false, is_news: false, is_sports: true, is_kids: false, image_url: Some("art/cup.png".to_owned()) }).await?;
    create!(Timer { channel_id: channel.id, program_id: Some(program.id), series_timer_id: None, name: "Cup".to_owned(), start_date: start, end_date: end, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    recorder::tick().await?;
    finish_recording().await?;

    let dir = app::models::disk_file("media", "recordings/Cup")?;
    let names: Vec<String> = std::fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let nfo = names.iter().find(|n| n.ends_with(".nfo")).unwrap_or_else(|| panic!("{names:?}"));
    let nfo = std::fs::read_to_string(dir.join(nfo))?;
    assert!(nfo.contains("<movie>") && nfo.contains("<plot>Big match</plot>") && nfo.contains("<lockdata>true</lockdata>"), "{nfo}");
    assert!(nfo.contains("<genre>Football</genre>") && nfo.contains("<genre>Sports</genre>"), "{nfo}");
    assert!(names.iter().any(|n| n == "poster.png"), "{names:?}");

    let sports = app.get("/LiveTv/Recordings?IsSports=true").header("authorization", &t).await.assert_ok().json();
    assert_eq!(sports["TotalRecordCount"], 1, "{sports}");
    assert!(sports["Items"][0]["ImageTags"]["Primary"].is_string(), "{sports}");
    app.get("/LiveTv/Recordings?IsKids=true").header("authorization", &t).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    // Jellyfin joins the genres of both flags: either matches.
    app.get("/LiveTv/Recordings?IsKids=true&IsSports=true").header("authorization", &t).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn deleting_a_recorded_item_drops_its_recording(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true, policy: Some(UserPolicy { enable_content_deletion: true, ..UserPolicy::default() }) }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[]).await?;
    let start = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    create!(Timer { channel_id: channel.id, program_id: None, series_timer_id: None, name: "News One".to_owned(), start_date: start, end_date: "2099-01-01T19:00:00Z".parse::<Timestamp>()?, pre_padding_seconds: 0, post_padding_seconds: 0, status: "New".to_owned() }).await?;
    recorder::tick().await?;
    finish_recording().await?;
    let id = Item::first_where(Item::kind.eq("Movie")).await?.unwrap().id.simple().to_string();
    app.delete(format!("/Items/{id}")).header("authorization", &t).await.assert_no_content();
    assert_eq!(Recording::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_series_timer_skips_the_episodes_already_in_the_library(_app: Application) -> laravel::Result<()> {
    let channel = channel(&[]).await?;
    for (episode, start) in [(2, "2099-01-01T18:00:00Z"), (3, "2099-01-02T18:00:00Z")] {
        let start: Timestamp = start.parse()?;
        create!(Program { channel_id: channel.id, title: "Evening".to_owned(), episode_title: None, overview: None, start_date: start, end_date: start, categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false, season_number: Some(1), episode_number: Some(episode) }).await?;
    }
    let series = create!(Item { kind: "Series", name: "Evening", sort_name: "evening" }).await?;
    create!(Item { kind: "Episode", name: "Pilot", sort_name: "pilot", series_id: series.id, parent_index_number: 1, index_number: 2 }).await?;
    let timer = create!(SeriesTimer { name: "Evening".to_owned(), channel_id: Some(channel.id), record_any_channel: false, record_new_only: false, days: db::Json(Vec::new()), pre_padding_seconds: 0, post_padding_seconds: 0, keep_up_to: 0, skip_episodes_in_library: true, record_any_time: true, keep_until: "UntilDeleted".to_owned(), priority: 0, program_id: None }).await?;
    timer.schedule().await?;
    // The episode in the library gets a cancelled timer, as Jellyfin's.
    let booked: Vec<(Timestamp, String)> = Timer::query().get().await?.into_iter().map(|t| (t.start_date, t.status)).collect();
    assert_eq!(booked, [("2099-01-01T18:00:00Z".parse::<Timestamp>()?, "Cancelled".to_owned()), ("2099-01-02T18:00:00Z".parse::<Timestamp>()?, "New".to_owned())]);
    Ok(())
}

#[laravel::test]
async fn a_series_timer_books_one_airing_of_a_show_and_a_programme_on_air(_app: Application) -> laravel::Result<()> {
    let channel = channel(&[]).await?;
    let on_air = laravel::now().timestamp() - 600.seconds();
    let airings = [(Some(5), None, "2099-01-02T18:00:00Z"), (Some(5), None, "2099-01-01T18:00:00Z"), (Some(6), None, "2099-01-03T18:00:00Z"), (None, Some("Finale"), "2099-01-04T18:00:00Z"), (None, Some("Finale"), "2099-01-05T18:00:00Z"), (None, None, "2099-01-06T18:00:00Z"), (None, None, "2099-01-07T18:00:00Z")];
    for (episode, episode_title, start) in airings {
        let start: Timestamp = start.parse()?;
        create!(Program { channel_id: channel.id, title: "Evening".to_owned(), episode_title: episode_title.map(str::to_owned), overview: None, start_date: start, end_date: start + 1.hour(), categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false, season_number: episode.is_some().then_some(1), episode_number: episode }).await?;
    }
    create!(Program { channel_id: channel.id, title: "Evening".to_owned(), episode_title: None, overview: None, start_date: on_air, end_date: on_air + 1.hour(), categories: db::Json(Vec::new()), is_movie: false, is_series: true, is_news: false, is_sports: false, is_kids: false, season_number: None, episode_number: None }).await?;
    let timer = create!(SeriesTimer { name: "Evening".to_owned(), channel_id: Some(channel.id), record_any_channel: false, record_new_only: false, days: db::Json(Vec::new()), pre_padding_seconds: 0, post_padding_seconds: 0, keep_up_to: 0, skip_episodes_in_library: false, record_any_time: true, keep_until: "UntilDeleted".to_owned(), priority: 0, program_id: None }).await?;
    timer.schedule().await?;
    let mut booked: Vec<(Timestamp, String)> = Timer::query().get().await?.into_iter().map(|t| (t.start_date, t.status)).collect();
    booked.sort();
    let status: Vec<&str> = booked.iter().map(|(_, s)| s.as_str()).collect();
    // The programme on air first, then the second airing of S1E5 and of "Finale" cancelled; untitled airings are not compared.
    assert_eq!(status, ["New", "New", "Cancelled", "New", "New", "Cancelled", "New", "New"], "{booked:?}");
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn a_viewer_cannot_open_a_channel_on_a_tuner_busy_recording(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let first = channel(&[]).await?;
    let second = create!(Channel { tuner_host_id: first.tuner_host_id, stream_url: "https://tuner.test/stream/2".to_owned(), tvg_id: None, guide_id: None, name: "Sport One".to_owned(), number: None, logo: None, group_title: None }).await?;
    let now = laravel::now().timestamp();
    create!(Recording { timer_id: None, series_timer_id: None, channel_id: Some(first.id), name: "News One".to_owned(), episode_title: None, overview: None, path: "recordings/x.ts".to_owned(), start_date: now, end_date: now, status: "InProgress".to_owned() }).await?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.get(format!("/Videos/{}/live.m3u8?ApiKey={t}", second.id.simple())).await.assert_status(500);
    Ok(())
}

#[laravel::test]
async fn a_timer_and_its_defaults_carry_their_external_ids(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z")]).await?;
    let program = app.get("/LiveTv/Programs").header("authorization", &t).await.assert_ok().json()["Items"][0]["Id"].as_str().unwrap().to_owned();
    let body = json!({ "ChannelId": channel.id.simple().to_string(), "ProgramId": program, "StartDate": "2099-01-01T18:00:00Z", "EndDate": "2099-01-01T19:00:00Z", "PrePaddingSeconds": 0, "PostPaddingSeconds": 0 });
    app.post("/LiveTv/Timers").header("authorization", &t).json(body).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", &t).await.assert_ok().json();
    let timer = &timers["Items"][0];
    assert_eq!(timer["ExternalId"], timer["Id"], "{timers}");
    assert_eq!(timer["ExternalChannelId"], channel.id.simple().to_string(), "{timers}");
    let defaults = app.get(format!("/LiveTv/Timers/Defaults?programId={program}")).header("authorization", &t).await.assert_ok().json();
    assert_eq!(defaults["ImageTags"], json!({}), "{defaults}");
    Ok(())
}

#[laravel::test]
async fn a_series_timer_keeps_the_programme_it_was_made_from(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let channel = channel(&[("Evening", "2099-01-01T18:00:00Z")]).await?;
    let program = app.get("/LiveTv/Programs").header("authorization", &t).await.assert_ok().json()["Items"][0]["Id"].as_str().unwrap().to_owned();
    let body = json!({ "Name": "Evening", "ChannelId": channel.id.simple().to_string(), "ProgramId": program, "RecordAnyChannel": false, "RecordNewOnly": false, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    app.post("/LiveTv/SeriesTimers").header("authorization", &t).json(body).await.assert_no_content();
    let series = app.get("/LiveTv/SeriesTimers").header("authorization", &t).await.assert_ok().json();
    assert_eq!(series["Items"][0]["ProgramId"].as_str(), Some(program.as_str()), "{series}");
    let id = series["Items"][0]["Id"].as_str().unwrap();
    let one = app.get(format!("/LiveTv/SeriesTimers/{id}")).header("authorization", &t).await.assert_ok().json();
    assert_eq!(one["ProgramId"].as_str(), Some(program.as_str()), "{one}");
    Ok(())
}

#[laravel::test]
async fn a_series_folder_under_the_media_root_holds_its_recordings(_app: Application) -> laravel::Result<()> {
    use app::jellyfin::live_tv::options::{Options, Show};
    let show = Show { name: "News: Night", episode_title: Some("Pilot"), season: Some(1), episode: Some(2), year: Some(2020), series: true, movie: false, kids: false, sports: false, start: laravel::time::Timestamp::UNIX_EPOCH };
    let options = Options { series_recording_path: Some(format!("{}/shows", app::jellyfin::name_id::media_root())), ..Options::default() };
    assert!(options.recording_path(&show).starts_with("shows/News  Night/Season 1/"));
    Ok(())
}
