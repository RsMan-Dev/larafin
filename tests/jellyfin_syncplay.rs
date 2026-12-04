use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn a_group_is_created_listed_and_left(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="s1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await.json();
    let token = login["AccessToken"].as_str().unwrap().to_owned();
    let post = |path: &str| app.post(path.to_owned()).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    post("/SyncPlay/Pause").await.assert_no_content();
    post("/SyncPlay/New").json(json!({ "GroupName": " Soirée " })).await.assert_ok().assert_json_path("GroupName", "Soirée").assert_json_path("State", "Idle");
    let groups = get("/SyncPlay/List".into()).await.assert_ok().json();
    assert_eq!(groups[0]["GroupName"], "Soirée");
    assert_eq!(groups[0]["Participants"][0], user.name.as_str());
    let id = groups[0]["GroupId"].as_str().unwrap().to_owned();
    post("/SyncPlay/SetNewQueue").json(json!({ "PlayingQueue": ["0123456789abcdef0123456789abcdef"], "PlayingItemPosition": 0, "StartPositionTicks": 0 })).await.assert_no_content();
    post("/SyncPlay/Ready").json(json!({ "IsPlaying": true })).await.assert_no_content();
    get(format!("/SyncPlay/{id}")).await.assert_ok().assert_json_path("State", "Playing");
    post("/SyncPlay/Pause").await.assert_no_content();
    get(format!("/SyncPlay/{id}")).await.assert_ok().assert_json_path("State", "Paused");
    post("/SyncPlay/SetRepeatMode").json(json!({ "Mode": "Nope" })).await.assert_bad_request();
    post("/SyncPlay/Leave").await.assert_no_content();
    get(format!("/SyncPlay/{id}")).await.assert_not_found();
    Ok(())
}
