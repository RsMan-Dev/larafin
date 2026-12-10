use app::jellyfin::live_tv::guide;
use app::models::User;
use laravel::http::client;
use laravel::model::create;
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
    app.get(format!("/LiveTv/LiveStreamFiles/{news}/stream.ts?ApiKey={t}")).await.assert_redirect_to("https://tuner.test/stream/1");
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
    let not_airing = app.get("/LiveTv/Programs?IsAiring=false").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(names(&not_airing), ["Apple", "Zebra"], "{not_airing}");
    assert_eq!(not_airing["TotalRecordCount"], 2, "{not_airing}");

    let uncounted = app.get("/LiveTv/Programs?Limit=1&EnableTotalRecordCount=false").header("authorization", &auth).await.assert_ok().json();
    assert_eq!(uncounted["TotalRecordCount"], 1, "{uncounted}");
    Ok(())
}

#[laravel::test]
async fn live_tv_reads_need_access_and_timer_writes_need_management(app: Application) -> laravel::Result<()> {
    let blocked = create!(User { name: "blocked", password: "password", policy: Some(app::models::LazyJson::from(app::models::UserPolicy { enable_live_tv_access: false, ..Default::default() })) }).await?;
    let viewer = User::factory().create().await?;
    let manager = create!(User { name: "manager", password: "password", policy: Some(app::models::LazyJson::from(app::models::UserPolicy { enable_live_tv_management: true, ..Default::default() })) }).await?;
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
    app.post(format!("/LiveStreams/Close?LiveStreamId={id}")).header("authorization", auth(&b)).await.assert_forbidden();
    app.post("/LiveStreams/Open").header("authorization", auth(&b)).json(json!({ "OpenToken": id.to_string() })).await.assert_forbidden();
    app.get(format!("/LiveTv/LiveStreamFiles/{id}/stream.ts")).header("authorization", auth(&v)).await.assert_redirect_to("https://tuner.test/stream/1");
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
    let blocked = create!(User { name: "blocked", password: "password", policy: Some(app::models::LazyJson::from(app::models::UserPolicy { enable_live_tv_access: false, ..Default::default() })) }).await?;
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
