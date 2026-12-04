use app::models::{Item, Library, User, UserItem};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User, device: &str) -> String {
    let auth = format!(r#"MediaBrowser Client="Test", Device="Box", DeviceId="{device}", Version="1""#);
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn auth(token: &str) -> String {
    format!("MediaBrowser Token=\"{token}\"")
}

#[laravel::test]
async fn a_configuration_sent_back_as_served_is_saved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = token(&app, &user, "d1").await;
    let me = app.get("/Users/Me").header("authorization", auth(&t)).await.assert_ok().json();
    let mut configuration = me["Configuration"].clone();
    configuration["AudioLanguagePreference"] = json!("fre");
    configuration["SubtitleMode"] = json!("Always");
    let uid = me["Id"].as_str().unwrap();
    app.post(format!("/Users/Configuration?userId={uid}")).header("authorization", auth(&t)).json(configuration.clone()).await.assert_no_content();
    configuration["SubtitleLanguagePreference"] = json!(null);
    app.post(format!("/Users/{uid}/Configuration")).header("authorization", auth(&t)).json(configuration).await.assert_no_content();
    app.get("/Users/Me").header("authorization", auth(&t)).await.assert_ok()
        .assert_json_path("Configuration.AudioLanguagePreference", "fre").assert_json_path("Configuration.SubtitleLanguagePreference", "");
    Ok(())
}

#[laravel::test]
async fn a_start_counts_a_play_and_a_short_film_stopped_midway_is_played(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let short = create!(Item { library_id: library.id, kind: "Movie", name: "Short", sort_name: "short", runtime_seconds: 120 }).await?;
    let t = token(&app, &user, "d1").await;
    let report = |seconds: i64| json!({ "ItemId": short.id.simple().to_string(), "PositionTicks": seconds * 10_000_000 });
    app.post("/Sessions/Playing").header("authorization", auth(&t)).json(report(0)).await.assert_no_content();
    // Under MinResumeDurationSeconds (300), any position past MinResumePct marks the film played.
    app.post("/Sessions/Playing/Stopped").header("authorization", auth(&t)).json(report(60)).await.assert_no_content();
    let row = UserItem::first_where(UserItem::item_id.eq(short.id)).await?.expect("user item");
    assert_eq!((row.play_count, row.played, row.position_seconds), (1, true, 0));
    Ok(())
}

#[laravel::test]
async fn an_owner_deletes_a_playlist_and_others_get_401(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat" }).await?;
    let t = token(&app, &user, "d1").await;
    let list = app.post("/Playlists").header("authorization", auth(&t)).json(json!({ "Name": "Mine" })).await.assert_ok().json();
    let id = list["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items/{id}")).header("authorization", auth(&t)).await.assert_ok().assert_json_path("CanDelete", true);
    app.delete(format!("/Items/{}", movie.id.simple())).header("authorization", auth(&t)).await.assert_status(401);
    app.delete(format!("/Items/{id}")).header("authorization", auth(&t)).await.assert_no_content();
    assert!(Item::find(laravel::str::Uuid::parse_str(&id).unwrap()).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn sessions_filter_on_the_device_id(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin = User::first_where(User::name.eq("root")).await?.unwrap();
    let t = token(&app, &admin, "tv").await;
    token(&app, &admin, "phone").await;
    app.get("/Sessions").header("authorization", auth(&t)).await.assert_ok().assert_json_count(2);
    app.get("/Sessions?deviceId=PHONE").header("authorization", auth(&t)).await.assert_ok().assert_json_count(1).assert_json_path("0.DeviceId", "phone");
    Ok(())
}

#[laravel::test]
async fn display_preferences_carry_jellyfin_defaults(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = token(&app, &user, "d1").await;
    let prefs = app.get("/DisplayPreferences/usersettings?client=emby").header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(prefs["CustomPrefs"], json!({ "chromecastVersion": "stable", "skipForwardLength": "30000", "skipBackLength": "10000",
        "enableNextVideoInfoOverlay": "False", "tvhome": null, "dashboardTheme": null }));
    // A client sending the nulls back (as the defaults showed them) keeps nulls; a save without the keys stores empty ones.
    let url = "/DisplayPreferences/usersettings?client=emby";
    app.post(url).header("authorization", auth(&t)).json(json!({ "CustomPrefs": { "tvhome": null, "dashboardTheme": null } })).await.assert_no_content();
    let kept = app.get(url).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!((&kept["CustomPrefs"]["tvhome"], &kept["CustomPrefs"]["dashboardTheme"]), (&json!(null), &json!(null)));
    app.post(url).header("authorization", auth(&t)).json(json!({ "CustomPrefs": {} })).await.assert_no_content();
    assert_eq!(app.get(url).header("authorization", auth(&t)).await.assert_ok().json()["CustomPrefs"]["tvhome"], "");
    Ok(())
}

#[laravel::test]
async fn every_jellyfin_task_is_listed_and_the_idle_ones_start_harmlessly(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin = User::first_where(User::name.eq("root")).await?.unwrap();
    let t = token(&app, &admin, "d1").await;
    app.get("/ScheduledTasks").header("authorization", auth(&t)).await.assert_ok().assert_json_count(20);
    let shown = app.get("/ScheduledTasks?isHidden=false").header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(shown.as_array().unwrap().len(), 18);
    let task = shown.as_array().unwrap().iter().find(|t| t["Key"] == "DeleteTranscodeFiles").unwrap().clone();
    assert_eq!((task["Name"].as_str(), task["Triggers"][0]["Type"].as_str()), (Some("Clean Transcode Directory"), Some("StartupTrigger")));
    app.post("/ScheduledTasks/Running/DeleteTranscodeFiles").header("authorization", auth(&t)).await.assert_no_content();
    app.get("/ScheduledTasks/DeleteTranscodeFiles").header("authorization", auth(&t)).await.assert_ok()
        .assert_json_path("State", "Idle").assert_json_path("LastExecutionResult.Status", "Completed");
    Ok(())
}
