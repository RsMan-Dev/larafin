use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn a_group_is_created_listed_and_left(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="s1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await.json();
    let token = login["AccessToken"].as_str().unwrap().to_owned();
    let post = |path: &str| app.post(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    post("/SyncPlay/Pause").await.assert_forbidden();
    post("/SyncPlay/New").json(json!({ "GroupName": " Soirée " })).await.assert_ok().assert_json_path("GroupName", "Soirée").assert_json_path("State", "Idle");
    let groups = get("/SyncPlay/List".into()).await.assert_ok().json();
    assert_eq!(groups[0]["GroupName"], "Soirée");
    assert_eq!(groups[0]["Participants"][0], user.name.as_str());
    let id = groups[0]["GroupId"].as_str().unwrap().to_owned();
    post("/SyncPlay/SetNewQueue").json(json!({ "PlayingQueue": ["0123456789abcdef0123456789abcdef"], "PlayingItemPosition": 0, "StartPositionTicks": 0 })).await.assert_no_content();
    post("/SyncPlay/Ready").json(json!({ "IsPlaying": true })).await.assert_no_content();
    // Without the playing item's id the member is sent the queue and does not count as ready.
    assert_ne!(get(format!("/SyncPlay/{id}")).await.assert_ok().json()["State"], "Playing");
    post("/SyncPlay/Pause").await.assert_no_content();
    get(format!("/SyncPlay/{id}")).await.assert_ok();
    post("/SyncPlay/SetRepeatMode").json(json!({ "Mode": "Nope" })).await.assert_bad_request();
    post("/SyncPlay/SetShuffleMode").json(json!({ "Mode": "Nope" })).await.assert_bad_request();
    post("/SyncPlay/Leave").await.assert_no_content();
    get(format!("/SyncPlay/{id}")).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn joining_an_unknown_group_answers_no_content(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="s2", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await.json();
    let token = login["AccessToken"].as_str().unwrap().to_owned();
    // Jellyfin answers a GroupDoesNotExist message over the socket, not an HTTP error.
    app.post("/SyncPlay/Join").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "GroupId": "0123456789abcdef0123456789abcdef" })).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn a_jump_while_paused_plays_the_new_item(_app: Application) -> laravel::Result<()> {
    let session = 7_701;
    larafin_syncplay::create(session, "tester", "Jump".into());
    larafin_syncplay::with(session, |g| g.set_queue(vec!["a".into(), "b".into()], 0, 0));
    larafin_syncplay::with(session, |g| g.ignore_wait(session, true));
    larafin_syncplay::with(session, |g| g.pause());
    larafin_syncplay::with(session, |g| g.go_to(1, true, "NextItem"));
    larafin_syncplay::with(session, |g| g.ignore_wait(session, true));
    assert_eq!(larafin_syncplay::with(session, |g| serde_json::to_value(g.info())).unwrap()?["State"], "Playing");
    larafin_syncplay::leave(session);
    Ok(())
}


#[laravel::test]
async fn a_member_ready_far_from_the_group_is_sought_back(_app: Application) -> laravel::Result<()> {
    let session = 7_702;
    larafin_syncplay::create(session, "tester", "Seek".into());
    larafin_syncplay::with(session, |g| g.set_queue(vec!["a".into()], 0, 0));
    let item = larafin_syncplay::with(session, |g| g.current().map(|e| e.playlist_item_id.clone())).flatten();
    larafin_syncplay::with(session, |g| g.ping(session, 40));
    // Ten seconds ahead of the group: sent a Seek, not counted as ready, so the group keeps waiting.
    larafin_syncplay::with(session, |g| g.ready(session, item.as_deref(), None, 100_000_000, false));
    assert_eq!(larafin_syncplay::with(session, |g| serde_json::to_value(g.info())).unwrap()?["State"], "Waiting");
    larafin_syncplay::with(session, |g| g.ready(session, item.as_deref(), None, 0, false));
    assert_eq!(larafin_syncplay::with(session, |g| serde_json::to_value(g.info())).unwrap()?["State"], "Playing");
    larafin_syncplay::leave(session);
    Ok(())
}
