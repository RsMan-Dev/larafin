use app::jellyfin::live_tv::guide;
use app::models::{Channel, GuideChannel, ListingProvider, Program, TunerHost, User};
use laravel::db;
use laravel::time::Timestamp;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

const PLAYLIST: &str = "#EXTM3U\n#EXTINF:-1 tvg-id=\"news.1\" tvg-logo=\"https://logo.test/news.png\" group-title=\"News\",News One\nhttps://tuner.test/stream/1\n#EXTINF:-1 tvg-id=\"sport.1\",Sport One\nhttps://tuner.test/stream/2\n";

const XMLTV: &str = r#"<tv>
  <channel id="news.1"><display-name>News One</display-name></channel>
  <programme start="20990101180000 +0000" stop="20990101190000 +0000" channel="news.1"><title>Evening</title><category>News</category><icon src="https://img.test/evening.png"/></programme>
</tv>"#;

#[laravel::test]
async fn channels_and_programmes_come_from_the_tuner_and_the_guide(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(PLAYLIST.as_bytes().to_vec()))
        .with("guide.test/xmltv.xml*", client::response().body(XMLTV.as_bytes().to_vec()))
        .with("tuner.test/stream/1*", client::response().body(b"TS".to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);

    app.post("/LiveTv/TunerHosts").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_forbidden();
    let tuner = app.post("/LiveTv/TunerHosts").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok().json();
    app.post("/LiveTv/ListingProviders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();
    http.assert_sent(|r| r.url().contains("lineup.m3u"));
    // Jellyfin keeps the tuners in livetv.json, where the dashboard lists them; the same Id edits the tuner.
    let config = app.get("/System/Configuration/livetv").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(config["TunerHosts"][0]["Url"], "https://tuner.test/lineup.m3u", "{config}");
    assert_eq!(config["TunerHosts"][0]["AllowStreamSharing"], true, "{config}");
    let edit = json!({ "Id": tuner["Id"], "Type": "m3u", "Url": "https://tuner.test/lineup.m3u", "FriendlyName": "Roof" });
    app.post("/LiveTv/TunerHosts").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(edit).await.assert_ok().assert_json_path("Id", tuner["Id"].clone());
    let config = app.get("/System/Configuration/livetv").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(config["TunerHosts"].as_array().map(Vec::len), Some(1), "{config}");
    assert_eq!(config["TunerHosts"][0]["FriendlyName"], "Roof", "{config}");

    let channels = app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(channels["TotalRecordCount"], 2, "{channels}");
    assert_eq!(channels["Items"][0]["Name"], "News One", "{channels}");
    let news = channels["Items"][0]["Id"].as_str().unwrap().to_owned();
    let tag = channels["Items"][0]["ImageTags"]["Primary"].as_str().unwrap().to_owned();
    assert!(!tag.contains("http"), "{channels}");
    let single = app.get(format!("/LiveTv/Channels/{news}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(single["DisplayPreferencesId"], "b5f10d1557c81848cb2d3b2fda19134d", "{single}");
    assert_eq!(single["ParentId"].as_str().unwrap().len(), 32, "{single}");
    assert_eq!(single["MediaSources"][0]["Type"], "Placeholder", "{single}");
    let created = single["DateCreated"].as_str().unwrap();
    assert!(created.ends_with('Z') && created.split('.').nth(1).unwrap().len() == 8, "{single}");
    app.get(format!("/Items/{news}/Images/Primary?tag={tag}")).await.assert_redirect_to("https://logo.test/news.png");
    app.get(format!("/LiveTv/LiveStreamFiles/{news}/stream.ts")).await.assert_status(401);
    // The tuner's stream is relayed, not redirected: the client never needs the tuner's address.
    app.get(format!("/LiveTv/LiveStreamFiles/{news}/stream.ts?ApiKey={t}")).await.assert_ok().assert_header_contains("content-type", "video/mp2t");
    app.get(format!("/LiveTv/LiveStreamFiles/{news}/stream.bad%20name?ApiKey={t}")).await.assert_bad_request();
    app.get("/LiveTv/Tuners/Discvover").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();

    let programs = app.get(format!("/LiveTv/Programs?ChannelIds={news}&Fields=Genres")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(programs["TotalRecordCount"], 1, "{programs}");
    assert_eq!(programs["Items"][0]["Name"], "Evening");
    assert_eq!(programs["Items"][0]["Genres"], json!(["News"]));
    assert_eq!(programs["Items"][0]["IsNews"], true);
    assert_eq!(programs["Items"][0]["UserData"]["Played"], false, "{programs}");
    assert_eq!(programs["Items"][0]["BackdropImageTags"], json!([]), "{programs}");
    let program = programs["Items"][0]["Id"].as_str().unwrap();
    assert!(programs["Items"][0]["ImageTags"]["Primary"].is_string(), "{programs}");
    app.get(format!("/Items/{program}/Images/Primary")).await.assert_redirect_to("https://img.test/evening.png");

    let info = app.get("/LiveTv/Info").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(info["IsEnabled"], true, "{info}");
    assert_eq!(info["Services"][0]["HasUpdateAvailable"], false, "{info}");

    let playback = app.get(format!("/Items/{news}/PlaybackInfo")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(playback["MediaSources"][0]["Id"], news, "{playback}");
    assert_eq!(playback["MediaSources"][0]["SupportsTranscoding"], true);
    app.delete(format!("/LiveTv/TunerHosts?id={}", tuner["Id"].as_str().unwrap())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    app.get("/System/Configuration/livetv").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TunerHosts", json!([]));
    Ok(())
}

const SERIES_XMLTV: &str = r#"<tv>
  <channel id="news.1"><display-name>News One</display-name></channel>
  <programme start="20990101180000 +0000" stop="20990101183000 +0000" channel="news.1"><title>Quiz</title><sub-title>Final</sub-title><episode-num system="xmltv_ns">0.4.</episode-num><date>2020</date><previously-shown/></programme>
  <programme start="20990102180000 +0000" stop="20990102183000 +0000" channel="news.1"><title>Quiz</title><episode-num system="xmltv_ns">0.5.</episode-num><new/><live/></programme>
  <programme start="20990103180000 +0000" stop="20990103200000 +0000" channel="news.1"><title>Alien</title><sub-title>Cut</sub-title><category>Movie</category><category>Family</category></programme>
</tv>"#;

const NUMBERED: &str = "#EXTM3U\n#EXTINF:-1 tvg-chno=\"12\",Alpha\nhttps://tuner.test/a\n#EXTINF:-1 tvg-chno=\"3\",Zeta\nhttps://tuner.test/z\n#EXTINF:-1,Beta News\nhttps://tuner.test/b\n";

#[laravel::test]
async fn the_guide_reads_episodes_and_repeats_and_keeps_programme_ids(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(PLAYLIST.as_bytes().to_vec()))
        .with("guide.test/xmltv.xml*", client::response().body(SERIES_XMLTV.as_bytes().to_vec()))
        .with("tuner.test/numbered.m3u*", client::response().body(NUMBERED.as_bytes().to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let info = app.get("/LiveTv/Info").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((info["IsEnabled"].as_bool(), info["EnabledUsers"].as_array().map(Vec::len)), (Some(true), Some(0)), "{info}");
    assert_eq!(info["Services"][0]["Name"], "Emby", "{info}");
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();
    guide::refresh().await?;

    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/numbered.m3u" })).await.assert_ok();
    guide::refresh().await?;
    let channels = app.get("/LiveTv/Channels?StartIndex=1&Limit=10").header("authorization", &auth).await.assert_ok().json();
    let names: Vec<&str> = channels["Items"].as_array().unwrap().iter().map(|c| c["Name"].as_str().unwrap()).collect();
    assert_eq!((names, channels["TotalRecordCount"].as_u64()), (vec!["News One", "Sport One", "Zeta", "Alpha"], Some(5)), "unnumbered first, then by number");

    let list = |app: &Application| app.get("/LiveTv/Programs?Fields=Genres").header("authorization", &auth);
    let programs = list(&app).await.assert_ok().json();
    let [repeat, new, film] = [0, 1, 2].map(|i| programs["Items"][i].clone());
    assert_eq!((repeat["ParentIndexNumber"].as_i64(), repeat["IndexNumber"].as_i64(), repeat["ProductionYear"].as_i64()), (Some(1), Some(5), Some(2020)), "{repeat}");
    assert_eq!((repeat["IsRepeat"].as_bool(), repeat["IsSeries"].as_bool(), repeat["MediaType"].as_str()), (Some(true), Some(true), Some("Unknown")), "{repeat}");
    assert_eq!(repeat["RunTimeTicks"], 18_000_000_000i64, "{repeat}");
    assert_eq!((new["IsRepeat"].as_bool(), new["IsLive"].as_bool()), (None, Some(true)), "{new}");
    assert_eq!((film["IsMovie"].as_bool(), film["IsKids"].as_bool(), film["IsSeries"].as_bool(), film["EpisodeTitle"].as_str()), (Some(true), Some(true), None, None), "{film}");
    assert_eq!(film["Genres"], json!(["Movie", "Family"]), "{film}");
    let plain = app.get("/LiveTv/Programs").header("authorization", &auth).await.assert_ok().json();
    assert!(plain["Items"][2].get("Genres").is_none(), "Genres only when asked: {plain}");

    let body = json!({ "Name": "Quiz", "RecordAnyChannel": true, "RecordNewOnly": true, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    app.post("/LiveTv/SeriesTimers").header("authorization", &auth).json(body).await.assert_no_content();
    let timers = app.get("/LiveTv/Timers").header("authorization", &auth).await.assert_ok().json();
    // Jellyfin books the new episode and lists the repeat as a cancelled timer.
    let status = |t: &serde_json::Value, id: &serde_json::Value| t["Items"].as_array().unwrap().iter().find(|x| x["ProgramId"] == *id).map(|x| x["Status"].clone());
    assert_eq!(timers["TotalRecordCount"], 2, "{timers}");
    assert_eq!((status(&timers, &new["Id"]), status(&timers, &repeat["Id"])), (Some(json!("New")), Some(json!("Cancelled"))), "{timers}");
    let first = timers["Items"][0]["ProgramId"].clone();

    guide::refresh().await?;
    assert_eq!(list(&app).await.assert_ok().json()["Items"][1]["Id"], new["Id"], "a refresh keeps programme ids");
    let timers = app.get("/LiveTv/Timers").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((timers["TotalRecordCount"].clone(), timers["Items"][0]["ProgramId"].clone()), (json!(2), first), "{timers}");

    // As Jellyfin, a rule change cancels or books again its episodes, but never one a user cancelled.
    let series = app.get("/LiveTv/SeriesTimers").header("authorization", &auth).await.assert_ok().json()["Items"][0]["Id"].clone();
    let rule = |new_only: bool| json!({ "Name": "Quiz", "RecordAnyChannel": true, "RecordNewOnly": new_only, "Days": [], "PrePaddingSeconds": 0, "PostPaddingSeconds": 0, "KeepUpTo": 0 });
    let statuses = |timers: serde_json::Value| -> Vec<(String, String)> { timers["Items"].as_array().unwrap().iter().map(|t| (t["ProgramId"].as_str().unwrap().to_owned(), t["Status"].as_str().unwrap().to_owned())).collect() };
    let (rid, nid) = (repeat["Id"].as_str().unwrap().to_owned(), new["Id"].as_str().unwrap().to_owned());
    let mut seen = Vec::new();
    for new_only in [false, true, false] {
        app.post(format!("/LiveTv/SeriesTimers/{}", series.as_str().unwrap())).header("authorization", &auth).json(rule(new_only)).await.assert_no_content();
        let mut all = statuses(app.get("/LiveTv/Timers").header("authorization", &auth).await.assert_ok().json());
        all.sort();
        seen.push(all);
    }
    let book = |repeat: &str| { let mut v = vec![(rid.clone(), repeat.to_owned()), (nid.clone(), "New".to_owned())]; v.sort(); v };
    assert_eq!(seen, vec![book("New"), book("Cancelled"), book("New")]);
    let timers = app.get("/LiveTv/Timers").header("authorization", &auth).await.assert_ok().json();
    assert!(timers["Items"].as_array().unwrap().iter().all(|t| t.get("SeriesTimerId").is_some()), "{timers}");
    let repeat_timer = timers["Items"].as_array().unwrap().iter().find(|t| t["ProgramId"] == repeat["Id"]).unwrap()["Id"].as_str().unwrap().to_owned();
    app.delete(format!("/LiveTv/Timers/{repeat_timer}")).header("authorization", &auth).await.assert_no_content();
    for new_only in [true, false] {
        app.post(format!("/LiveTv/SeriesTimers/{}", series.as_str().unwrap())).header("authorization", &auth).json(rule(new_only)).await.assert_no_content();
    }
    let mut all = statuses(app.get("/LiveTv/Timers").header("authorization", &auth).await.assert_ok().json());
    all.sort();
    assert_eq!(all, book("Cancelled"), "a user's cancellation stays");
    Ok(())
}

/// Jellyfin numbers an M3U channel by `tvg-chno` or a numeric last URL segment; this one has neither.
const UNNUMBERED: &str = "#EXTM3U\n#EXTINF:-1,Test Un\nhttps://tuner.test/live/un.ts\n";

#[laravel::test]
async fn a_channel_without_number_leaves_its_number_keys_out(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(UNNUMBERED.as_bytes().to_vec()))
        .with("guide.test/xmltv.xml*", client::response().body(XMLTV.as_bytes().to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();
    let channels = app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().json();
    let sport = channels["Items"].as_array().unwrap().iter().find(|c| c["Name"] == "Test Un").unwrap();
    assert!(sport.get("Number").is_none() && sport.get("ChannelNumber").is_none(), "{sport}");
    assert_eq!(sport["LocationType"], "Remote", "{sport}");
    assert_eq!(sport["BackdropImageTags"], json!([]), "{sport}");
    assert!(sport.get("ChannelId").is_some_and(|v| v.is_null()), "{sport}");
    Ok(())
}

const SORT_XMLTV: &str = r#"<tv>
  <channel id="news.1"><display-name>News One</display-name></channel>
  <channel id="sport.1"><display-name>Sport One</display-name></channel>
  <programme start="20990201180000 +0000" stop="20990201190000 +0000" channel="sport.1"><title>Zebra</title><category>News</category></programme>
  <programme start="20990201180000 +0000" stop="20990201190000 +0000" channel="news.1"><title>Apple</title><category>Movie</category></programme>
  <programme start="20000101000000 +0000" stop="20991231000000 +0000" channel="news.1"><title>Live</title><category>News</category></programme>
</tv>"#;

#[laravel::test]
async fn programmes_sort_filter_and_count_as_jellyfin_does(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(PLAYLIST.as_bytes().to_vec()))
        .with("guide.test/xmltv.xml*", client::response().body(SORT_XMLTV.as_bytes().to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();
    let names = |page: &serde_json::Value| page["Items"].as_array().unwrap().iter().map(|i| i["Name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();

    // Equal starts are ordered by title; SortBy=Name and SortOrder=Descending are respected.
    let by_start = app.get("/LiveTv/Programs").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&by_start), ["Live", "Apple", "Zebra"], "{by_start}");
    let by_name = app.get("/LiveTv/Programs?SortBy=Name").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&by_name), ["Apple", "Live", "Zebra"], "{by_name}");
    let desc = app.get("/LiveTv/Programs?SortBy=Name&SortOrder=Descending").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&desc), ["Zebra", "Live", "Apple"], "{desc}");

    let genre = app.get("/LiveTv/Programs?Genres=Movie").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&genre), ["Apple"], "{genre}");
    // Jellyfin's Genres is pipe-delimited: a genre list names one of several genres.
    let either = app.get("/LiveTv/Programs?Genres=Nope|Movie").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&either), ["Apple"], "{either}");
    let not_airing = app.get("/LiveTv/Programs?IsAiring=false").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&not_airing), ["Apple", "Zebra"], "{not_airing}");
    assert_eq!(not_airing["TotalRecordCount"], 2, "{not_airing}");

    let uncounted = app.get("/LiveTv/Programs?Limit=1&EnableTotalRecordCount=false").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(uncounted["TotalRecordCount"], 1, "{uncounted}");
    Ok(())
}

#[laravel::test]
async fn live_tv_reads_need_access_and_timer_writes_need_management(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("tuner.test/stream/1*", client::response().body(b"TS".to_vec())).prevent_stray_requests();
    let blocked = create!(User { name: "blocked", password: "password", policy: Some(app::models::UserPolicy { enable_live_tv_access: false, ..Default::default() }) }).await?;
    let viewer = User::factory().create().await?;
    let manager = create!(User { name: "manager", password: "password", policy: Some(app::models::UserPolicy { enable_live_tv_management: true, ..Default::default() }) }).await?;
    let (b, v, m) = (token(&app, &blocked).await, token(&app, &viewer).await, token(&app, &manager).await);
    let auth = |t: &str| format!("MediaBrowser Token=\"{}\"", t);
    for path in ["/LiveTv/Channels", "/LiveTv/Programs", "/LiveTv/Timers", "/LiveTv/Info"] {
        app.get(path).header("authorization", auth(&b)).await.assert_forbidden();
    }
    app.get("/LiveTv/Timers").header("authorization", auth(&v)).await.assert_ok();
    // Without the management policy the delete is refused before the timer is looked up.
    let unknown = "/LiveTv/Timers/0123456789abcdef0123456789abcdef";
    app.delete(unknown).header("authorization", auth(&v)).await.assert_forbidden();
    app.delete(unknown).header("authorization", auth(&m)).await.assert_not_found();
    // A channel, its stream and the live stream endpoints are as closed as the lists.
    let host = create!(app::models::TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(app::models::Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let id = channel.id.simple();
    for path in [format!("/Items/{id}"), format!("/LiveTv/Channels/{id}"), format!("/LiveTv/LiveStreamFiles/{id}/stream.ts"), format!("/Videos/{id}/master.m3u8"),
        format!("/Videos/{id}/hls/live/0.ts"), format!("/LiveStreams/MediaInfo?LiveStreamId={id}"), format!("/LiveTv/LiveRecordings/{id}/stream")] {
        app.get(&path).header("authorization", auth(&b)).await.assert_forbidden();
    }
    app.post(format!("/Items/{id}/PlaybackInfo")).header("authorization", auth(&b)).json(json!({})).await.assert_forbidden();
    // As Jellyfin: the live stream calls need no live TV right; an open without a channel finds none.
    app.post(format!("/LiveStreams/Close?LiveStreamId={id}")).header("authorization", auth(&b)).await.assert_no_content();
    app.post("/LiveStreams/Close").header("authorization", auth(&b)).await.assert_bad_request();
    app.post("/LiveStreams/Open").header("authorization", auth(&b)).json(json!({ "OpenToken": id.to_string() })).await.assert_not_found();
    app.get(format!("/LiveTv/LiveStreamFiles/{id}/stream.ts")).header("authorization", auth(&v)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn items_serve_a_programme_by_id_and_the_channels_by_type(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(PLAYLIST.as_bytes().to_vec()))
        .with("guide.test/xmltv.xml*", client::response().body(XMLTV.as_bytes().to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/LiveTv/TunerHosts").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Type": "xmltv", "Path": "https://guide.test/xmltv.xml" })).await.assert_ok();

    let news = app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json()["Items"][0]["Id"].as_str().unwrap().to_owned();
    let programs = app.get(format!("/LiveTv/Programs?ChannelIds={news}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let program = programs["Items"][0]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items/{program}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("Type", "Program");
    app.get("/Items?IncludeItemTypes=TvChannel").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    app.get(format!("/Items?Ids={program}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Type", "Program").assert_json_path("Items.0.Id", program.as_str());
    let blocked = create!(User { name: "blocked", password: "password", policy: Some(app::models::UserPolicy { enable_live_tv_access: false, ..Default::default() }) }).await?;
    let b = token(&app, &blocked).await;
    app.get(format!("/Items?Ids={program}")).header("authorization", format!("MediaBrowser Token=\"{}\"", b)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn tuner_discovery_is_for_admins(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    app.get("/LiveTv/Tuners/Discover").header("authorization", format!("MediaBrowser Token=\"{v}\"")).await.assert_forbidden();
    // Jellyfin's misspelt route answers the same; without a device on the network the list is empty.
    let found = app.get("/LiveTv/Tuners/Discvover?newDevicesOnly=true").header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert!(found.is_array(), "{found}");
    Ok(())
}

#[laravel::test]
async fn a_local_guide_must_exist_and_its_password_stays_on_the_server(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _media = laravel::storage::fake("media")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    // As Jellyfin's XmlTv Validate: a local file that is not on the disk fails the save.
    app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "/media/guide.xml", "Password": "secret" })).await.assert_status(500);
    laravel::storage::disk("media")?.put("guide.xml", XMLTV.as_bytes().to_vec()).await?;
    let saved = app.post("/LiveTv/ListingProviders").header("authorization", &auth).json(json!({ "Type": "xmltv", "Path": "/media/guide.xml", "Password": "secret" })).await.assert_ok().json();
    assert!(saved.get("Password").is_none(), "{saved}");
    let providers = ListingProvider::query().get().await?;
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].password.as_ref().map(|p| p.as_str()), Some("secret"));
    Ok(())
}

#[laravel::test]
async fn channel_flags_sorting_and_unknown_deletes_as_jellyfin_does(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(app::models::TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    for (name, number) in [("Sport", "2"), ("News", "1")] {
        create!(app::models::Channel { tuner_host_id: host.id, stream_url: format!("https://tuner.test/stream/{name}"), tvg_id: None, guide_id: None, name: name.to_owned(), number: Some(number.to_owned()), logo: None, group_title: None }).await?;
    }
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    // A channel carries no news tag, so the flag finds none; a false flag finds them all.
    app.get("/LiveTv/Channels?isNews=true").header("authorization", &auth).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    app.get("/LiveTv/Channels?isNews=false").header("authorization", &auth).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    let first = app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(first["Items"][0]["Name"], "News", "{first}");
    let desc = app.get("/LiveTv/Channels?sortBy=SortName&sortOrder=Descending").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(desc["Items"][0]["Name"], "Sport", "{desc}");
    // Jellyfin answers 204 to a delete of an unknown tuner or guide, and removes nothing.
    app.delete("/LiveTv/TunerHosts?id=0123456789abcdef0123456789abcdef").header("authorization", &auth).await.assert_no_content();
    app.delete("/LiveTv/ListingProviders?id=0123456789abcdef0123456789abcdef").header("authorization", &auth).await.assert_no_content();
    app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    Ok(())
}

#[laravel::test]
async fn a_channel_carries_its_programme_on_air_unless_the_client_turns_it_off(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let now = laravel::now().timestamp().as_second();
    create!(Program { channel_id: channel.id, title: "On now".to_owned(), episode_title: None, overview: None, start_date: Timestamp::from_second(now - 1800)?, end_date: Timestamp::from_second(now + 1800)?, categories: db::Json(Vec::new()), is_movie: false, is_series: false, is_news: true, is_sports: false, is_kids: false }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let on = app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(on["Items"][0]["CurrentProgram"]["Name"], "On now", "{on}");
    let off = app.get("/LiveTv/Channels?addCurrentProgram=false").header("authorization", &auth).await.assert_ok().json();
    assert!(off["Items"][0]["CurrentProgram"].is_null(), "{off}");
    Ok(())
}

#[laravel::test]
async fn programmes_sort_by_runtime_and_production_year(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    // Long is the later one, made in 1999; short is an hour earlier, made in 2005.
    for (title, start, length, year) in [("Long", 20, 7200, 1999), ("Short", 18, 1800, 2005)] {
        // Both on 2099-01-01, from 18:00 or 20:00 UTC.
        let start = Timestamp::from_second(4_070_908_800 + start * 3600)?;
        let end = Timestamp::from_second(start.as_second() + length)?;
        create!(Program { channel_id: channel.id, title: title.to_owned(), episode_title: None, overview: None, start_date: start, end_date: end, categories: db::Json(Vec::new()), is_movie: false, is_series: false, is_news: true, is_sports: false, is_kids: false, production_year: Some(year) }).await?;
    }
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    for (sort, order, first) in [("Runtime", "Ascending", "Short"), ("Runtime", "Descending", "Long"), ("ProductionYear", "Ascending", "Long"), ("ProductionYear", "Descending", "Short")] {
        let programs = app.get(format!("/LiveTv/Programs?sortBy={sort}&sortOrder={order}")).header("authorization", &auth).await.assert_ok().json();
        assert_eq!(programs["Items"][0]["Name"], first, "{sort} {order}: {programs}");
    }
    Ok(())
}

#[laravel::test]
async fn recommended_airing_programmes_score_the_favorite_channel_first(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let now = laravel::now().timestamp().as_second();
    // Both on air now; the plain one starts first, so only the score puts the favorite channel on top. Of the same day, as the
    // days are listed one after the other: this failed in the minutes after midnight.
    let midnight = now - now.rem_euclid(86_400);
    let mut channels = Vec::new();
    for (name, start) in [("Plain", midnight.max(now - 1200)), ("Fav", midnight.max(now - 600))] {
        let channel = create!(Channel { tuner_host_id: host.id, stream_url: format!("https://tuner.test/stream/{name}"), tvg_id: None, guide_id: None, name: name.to_owned(), number: None, logo: None, group_title: None }).await?;
        create!(Program { channel_id: channel.id, title: name.to_owned(), episode_title: None, overview: None, start_date: Timestamp::from_second(start)?, end_date: Timestamp::from_second(now + 1800)?, categories: db::Json(Vec::new()), is_movie: false, is_series: false, is_news: true, is_sports: false, is_kids: false, production_year: None }).await?;
        channels.push(channel);
    }
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post(format!("/UserFavoriteItems/{}", channels[1].id.simple())).header("authorization", &auth).await.assert_ok();
    let programs = app.get("/LiveTv/Programs/Recommended?isAiring=true").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(programs["Items"][0]["Name"], "Fav", "{programs}");
    let limited = app.get("/LiveTv/Programs/Recommended?isAiring=true&limit=1&startIndex=1").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((limited["Items"].as_array().map(Vec::len), limited["Items"][0]["Name"].as_str()), (Some(1), Some("Fav")), "{limited}");
    Ok(())
}

#[laravel::test]
async fn a_channel_mapping_answers_the_tuner_channel_mapping(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let provider = create!(ListingProvider { kind: "xmltv".to_owned(), path: "https://guide.test/xmltv.xml".to_owned(), channels: db::Json(vec![GuideChannel { id: "news.1".to_owned(), name: "News One".to_owned() }]), password: None }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let t = token(&app, &admin).await;
    let mapped = app.post("/LiveTv/ChannelMappings").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ProviderId": provider.id.simple().to_string(), "TunerChannelId": channel.id.simple().to_string(), "ProviderChannelId": "news.1" })).await.assert_ok().json();
    assert_eq!(mapped["Name"], "News", "{mapped}");
    assert_eq!(mapped["ProviderChannelName"], "News One", "{mapped}");
    assert_eq!(mapped["ProviderChannelId"], "news.1", "{mapped}");
    assert_eq!(mapped["Id"], channel.id.simple().to_string(), "{mapped}");
    Ok(())
}

#[laravel::test]
async fn a_liked_channel_is_listed_by_is_liked_until_the_rating_is_cleared(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let id = channel.id.simple().to_string();
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    let liked = app.post(format!("/UserItems/{id}/Rating?likes=true")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(liked["Likes"], true, "{liked}");
    let listed = |path: &str| app.get(format!("/LiveTv/Channels{path}")).header("authorization", &auth);
    assert_eq!(listed("?isLiked=true").await.assert_ok().json()["TotalRecordCount"], 1);
    assert_eq!(listed("?isLiked=false").await.assert_ok().json()["TotalRecordCount"], 0);
    app.delete(format!("/UserItems/{id}/Rating")).header("authorization", &auth).await.assert_ok();
    assert_eq!(listed("?isLiked=true").await.assert_ok().json()["TotalRecordCount"], 0);
    Ok(())
}

#[laravel::test]
async fn recommended_airing_programmes_score_liked_channels_up_and_disliked_ones_down(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let now = laravel::now().timestamp().as_second();
    // Same start for all: only the rating orders them, the liked first, the disliked last.
    let mut channels = Vec::new();
    for name in ["Plain", "Liked", "Disliked"] {
        let channel = create!(Channel { tuner_host_id: host.id, stream_url: format!("https://tuner.test/stream/{name}"), tvg_id: None, guide_id: None, name: name.to_owned(), number: None, logo: None, group_title: None }).await?;
        create!(Program { channel_id: channel.id, title: name.to_owned(), episode_title: None, overview: None, start_date: Timestamp::from_second(now - 600)?, end_date: Timestamp::from_second(now + 1800)?, categories: db::Json(Vec::new()), is_movie: false, is_series: false, is_news: true, is_sports: false, is_kids: false, production_year: None }).await?;
        channels.push(channel);
    }
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post(format!("/UserItems/{}/Rating?likes=true", channels[1].id.simple())).header("authorization", &auth).await.assert_ok();
    app.post(format!("/UserItems/{}/Rating?likes=false", channels[2].id.simple())).header("authorization", &auth).await.assert_ok();
    let programs = app.get("/LiveTv/Programs/Recommended?isAiring=true").header("authorization", &auth).await.assert_ok().json();
    let names: Vec<&str> = programs["Items"].as_array().unwrap().iter().map(|p| p["Name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Liked", "Plain", "Disliked"], "{programs}");
    Ok(())
}

#[laravel::test]
async fn a_programme_carries_its_rating_and_its_creation(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let now = laravel::now().timestamp().as_second();
    create!(Program { channel_id: channel.id, title: "Evening".to_owned(), episode_title: None, overview: None, start_date: Timestamp::from_second(now - 600)?, end_date: Timestamp::from_second(now + 1800)?, categories: db::Json(Vec::new()), is_movie: false, is_series: false, is_news: true, is_sports: false, is_kids: false, production_year: None, official_rating: Some("TV-14".to_owned()), community_rating: Some(6.0), created_at: Some(Timestamp::from_second(now - 3600)?) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let programs = app.get("/LiveTv/Programs/Recommended?isAiring=true").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(programs["Items"][0]["OfficialRating"], "TV-14", "{programs}");
    assert_eq!(programs["Items"][0]["CommunityRating"], 6.0, "{programs}");
    assert!(programs["Items"][0]["DateCreated"].as_str().is_some_and(|d| d.starts_with(|c: char| c.is_ascii_digit())), "{programs}");
    Ok(())
}

#[laravel::test]
async fn a_channel_carries_the_likes_of_its_user(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let host = create!(TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = create!(Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    let id = channel.id.simple().to_string();
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let likes = |body: &serde_json::Value| body["Items"][0]["UserData"]["Likes"].clone();
    assert!(likes(&app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().json()).is_null());
    app.post(format!("/UserItems/{id}/Rating?likes=false")).header("authorization", &auth).await.assert_ok();
    assert_eq!(likes(&app.get("/LiveTv/Channels").header("authorization", &auth).await.assert_ok().json()), false);
    Ok(())
}


const PNG: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x02, 0x01, 0xA5, 0xC1, 0xA1, 0xF9, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82];
const RELATIVE: &[u8] = br#"[{"programID":"EP00000000","data":[{"uri":"assets/poster.jpg","width":"400","height":"600","text":"yes"}]}]"#;
const GONE: &[u8] = br#"[{"programID":"EP00000000","data":[{"uri":"assets/gone.jpg","width":"400","height":"600","text":"yes"}]}]"#;

fn sd_fake(token: &str) -> client::HttpFake {
    let absolute = br#"[{"programID":"EP00000000","data":[{"uri":"https://img.test/wide.jpg","width":"1280","height":"720","text":"yes"},{"uri":"https://img.test/poster.jpg","width":"400","height":"600","text":"yes"}]}]"#;
    sd_fake_with(token, absolute, client::response().body(PNG.to_vec()))
}

fn sd_fake_with(token: &str, metadata: &[u8], image: impl Into<client::FakeHandler>) -> client::HttpFake {
    let airing = Timestamp::from_second(laravel::now().timestamp().as_second() + 3600).unwrap().to_string();
    client::fake()
        .with("tuner.test/lineup.m3u*", client::response().body(PLAYLIST.as_bytes().to_vec()))
        .with("json.schedulesdirect.org/20141201/token*", client::response().body(format!(r#"{{"code":0,"message":"OK","token":"{token}"}}"#).into_bytes()))
        .with("json.schedulesdirect.org/20141201/status*", client::response().body(br#"{"code":0,"systemStatus":[{"status":"Online"}]}"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/lineups/USA-NY-1*", client::response().body(br#"{"code":0,"map":[{"stationID":"10021","channel":"5"},{"stationID":"10022","channel":"6"}],"stations":[{"stationID":"10021","name":"Five News"},{"stationID":"10022","name":"Six"}]}"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/lineups*", client::response().body(br#"{"code":0,"lineups":[{"lineup":"USA-NY-1"}]}"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/headends*", client::response().body(br#"[{"headend":"OTA","lineups":[{"name":"Local","lineup":"USA-NY-1","uri":"/20141201/lineups/USA-NY-1"}]}]"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/schedules*", client::response().body(format!(r#"[{{"stationID":"10021","code":0,"programs":[{{"programID":"EP0000000001","airDateTime":"{airing}","duration":1800,"new":true}}]}}]"#).into_bytes()))
        .with("json.schedulesdirect.org/20141201/programs*", client::response().body(br#"[{"programID":"EP0000000001","titles":[{"title120":"Evening News"}],"episodeTitle150":"Late Edition","descriptions":{"description1000":[{"description":"Headlines."}]},"genres":["News"],"entityType":"Episode","metadata":[{"Gracenote":{"season":2,"episode":5}}],"contentRating":[{"code":"TVPG"}],"hasImageArtwork":true}]"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/metadata/programs/*", client::response().body(metadata.to_vec()))
        .with("json.schedulesdirect.org/20141201/image/*", image)
        .prevent_stray_requests()
}

#[laravel::test]
async fn schedules_direct_checks_the_account_and_guides_the_mapped_stations(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = sd_fake("tok-1");
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true&validateListings=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-sd", "ListingsId": "USA-NY-1" })).await.assert_ok();
    http.assert_sent(|r| r.url().contains("/token"));
    http.assert_sent(|r| r.url().contains("/lineups"));

    let mut news = Channel::query().get().await?.into_iter().find(|c| c.name == "News One").unwrap();
    update!(news { guide_id: Some("10021".to_owned()) }).await?;
    guide::refresh().await?;

    http.assert_sent(|r| r.url().contains("/schedules") && r.data()[0]["stationID"] == "10021");
    assert!(http.sent().iter().all(|r| !(r.url().contains("/schedules") && r.data()[0]["stationID"] == "10022")), "an unmapped station is not asked");
    let providers = ListingProvider::query().get().await?;
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].username.as_deref(), Some("rsman-sd"));
    assert_eq!(providers[0].channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Five News", "Six"]);
    let programs = Program::query().get().await?;
    assert_eq!(programs.len(), 1, "{programs:?}");
    assert_eq!(programs[0].title, "Evening News");
    assert_eq!(programs[0].episode_title.as_deref(), Some("Late Edition"));
    assert!(programs[0].is_series);
    assert_eq!((programs[0].season_number, programs[0].episode_number), (Some(2), Some(5)));
    assert_eq!(programs[0].image_url.as_deref(), Some("https://img.test/poster.jpg"));
    assert_eq!((programs[0].thumb_image_url.as_deref(), programs[0].backdrop_image_url.as_deref()), (Some("https://img.test/wide.jpg"), None));
    Ok(())
}

#[laravel::test]
async fn schedules_direct_refuses_a_bad_login_and_a_missing_username(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("json.schedulesdirect.org/20141201/token*", client::response().body(br#"{"code":4001,"message":"INVALID_USERNAME"}"#.to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-bad" })).await.assert_status(401);
    app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect" })).await.assert_status(400);
    assert!(ListingProvider::query().get().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn schedules_direct_stops_while_the_service_reports_offline(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("json.schedulesdirect.org/20141201/token*", client::response().body(br#"{"code":0,"message":"OK","token":"t"}"#.to_vec()))
        .with("json.schedulesdirect.org/20141201/status*", client::response().body(br#"{"code":0,"systemStatus":[{"status":"Offline","message":"down"}]}"#.to_vec()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    for _ in 0..2 {
        app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true&validateListings=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-offline", "ListingsId": "USA-NY-1" })).await.assert_status(500);
    }
    assert!(ListingProvider::query().get().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn schedules_direct_downloads_a_relative_image_with_the_token(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = sd_fake_with("tok-2", RELATIVE, client::response().body(PNG.to_vec()));
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true&validateListings=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-relative", "ListingsId": "USA-NY-1" })).await.assert_ok();
    let mut news = Channel::query().get().await?.into_iter().find(|c| c.name == "News One").unwrap();
    update!(news { guide_id: Some("10021".to_owned()) }).await?;
    guide::refresh().await?;

    http.assert_sent(|r| r.url().contains("/image/assets/poster.jpg") && r.url().contains("token=tok-2"));
    let programs = Program::query().get().await?;
    assert!(programs[0].image_url.as_deref().is_some_and(|p| p.starts_with("images/uploads/")), "{programs:?}");
    Ok(())
}

#[laravel::test]
async fn schedules_direct_remembers_an_image_not_found_and_does_not_ask_again(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let image = client::sequence()
        .push(client::response().body(br#"{"code":5000,"message":"IMAGE_NOT_FOUND"}"#.to_vec()))
        .push(client::response().body(PNG.to_vec()));
    let http = sd_fake_with("tok-3", GONE, image);
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    app.post("/LiveTv/TunerHosts").header("authorization", &auth).json(json!({ "Type": "m3u", "Url": "https://tuner.test/lineup.m3u" })).await.assert_ok();
    app.post("/LiveTv/ListingProviders?pw=secret&validateLogin=true&validateListings=true").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-gone", "ListingsId": "USA-NY-1" })).await.assert_ok();
    let mut news = Channel::query().get().await?.into_iter().find(|c| c.name == "News One").unwrap();
    update!(news { guide_id: Some("10021".to_owned()) }).await?;
    guide::refresh().await?;
    guide::refresh().await?;

    assert_eq!(http.sent().iter().filter(|r| r.url().contains("/image/")).count(), 1);
    assert_eq!(Program::query().get().await?[0].image_url, None);
    Ok(())
}

#[laravel::test]
async fn schedules_direct_lineups_are_the_headends_of_the_postal_code(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = sd_fake("tok-2");
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    let saved = app.post("/LiveTv/ListingProviders?pw=secret").header("authorization", &auth).json(json!({ "Type": "SchedulesDirect", "Username": "rsman-lineup" })).await.assert_ok().json();
    let id = saved["Id"].as_str().unwrap().to_owned();
    assert!(saved.get("Password").is_none(), "{saved}");
    let lineups = app.get(format!("/LiveTv/ListingProviders/Lineups?id={id}&type=SchedulesDirect&location=10001&country=USA")).header("authorization", &auth).await.assert_ok().json();
    app.get("/LiveTv/ListingProviders/Lineups?type=SchedulesDirect&location=10001&country=USA").header("authorization", &auth).await.assert_status(401);
    assert_eq!(lineups[0]["Id"], "USA-NY-1", "{lineups}");
    assert_eq!(lineups[0]["Name"], "Local", "{lineups}");
    Ok(())
}
