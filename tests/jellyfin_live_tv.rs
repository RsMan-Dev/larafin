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
  <programme start="20990101180000 +0000" stop="20990101190000 +0000" channel="news.1"><title>Evening</title><category>News</category></programme>
</tv>"#;

#[laravel::test]
async fn channels_and_programmes_come_from_the_tuner_and_the_guide(app: Application) -> laravel::Result<()> {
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
    guide::refresh().await?;
    http.assert_sent(|r| r.url().contains("lineup.m3u"));

    let channels = app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(channels["TotalRecordCount"], 2, "{channels}");
    assert_eq!(channels["Items"][0]["Name"], "News One", "{channels}");
    let news = channels["Items"][0]["Id"].as_str().unwrap().to_owned();
    let tag = channels["Items"][0]["ImageTags"]["Primary"].as_str().unwrap().to_owned();
    assert!(!tag.contains("http"), "{channels}");
    app.get(format!("/Items/{news}/Images/Primary?tag={tag}")).await.assert_redirect_to("https://logo.test/news.png");
    app.get("/LiveTv/Tuners/Discvover").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();

    let programs = app.get(format!("/LiveTv/Programs?ChannelIds={news}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(programs["TotalRecordCount"], 1, "{programs}");
    assert_eq!(programs["Items"][0]["Name"], "Evening");
    assert_eq!(programs["Items"][0]["Genres"], json!(["News"]));
    assert_eq!(programs["Items"][0]["IsNews"], true);

    let info = app.get("/LiveTv/Info").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(info["IsEnabled"], true, "{info}");
    assert_eq!(info["Services"][0]["HasUpdateAvailable"], false, "{info}");

    let playback = app.get(format!("/Items/{news}/PlaybackInfo")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(playback["MediaSources"][0]["Id"], news, "{playback}");
    assert_eq!(playback["MediaSources"][0]["SupportsTranscoding"], true);
    app.delete(format!("/LiveTv/TunerHosts?id={}", tuner["Id"].as_str().unwrap())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/LiveTv/Channels").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}
