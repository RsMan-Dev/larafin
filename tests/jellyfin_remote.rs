use app::models::{Item, Library, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn session(app: &Application, user: &User, device: &str) -> (String, String) {
    let auth = format!(r#"MediaBrowser Client="Test", Device="Box", DeviceId="{device}", Version="1""#);
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await.json();
    (login["AccessToken"].as_str().unwrap().to_owned(), login["SessionInfo"]["Id"].as_str().unwrap().to_owned())
}

#[laravel::test]
async fn sessions_take_commands_from_their_owner_only(app: Application) -> laravel::Result<()> {
    let (me, mut other) = (User::factory().create().await?, User::factory().create().await?);
    let (token, mine) = session(&app, &me, "a").await;
    let (_, theirs) = session(&app, &other, "b").await;
    let post = |path: String| app.post(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    post(format!("/Sessions/{mine}/Playing/Pause")).await.assert_no_content();
    post(format!("/Sessions/{mine}/Playing?playCommand=PlayNow&itemIds=0123456789abcdef0123456789abcdef")).await.assert_no_content();
    post(format!("/Sessions/{mine}/Command")).json(serde_json::json!({ "Name": "GoHome" })).await.assert_no_content();
    post(format!("/Sessions/{mine}/Message")).json(serde_json::json!({ "Text": "Salut" })).await.assert_no_content();
    post(format!("/Sessions/{theirs}/Playing/Pause")).await.assert_forbidden();
    // Added to their session, I may drive it; attaching another user takes an administrator.
    update!(other { is_admin: true }).await?;
    let (their_token, _) = session(&app, &other, "c").await;
    app.post(format!("/Sessions/{theirs}/User/{}", me.id.simple())).header("authorization", format!("MediaBrowser Token=\"{their_token}\"")).await.assert_no_content();
    post(format!("/Sessions/{theirs}/Playing/Pause")).await.assert_no_content();
    post("/Sessions/999999/System/GoHome".into()).await.assert_not_found();
    post("/Sessions/Viewing?itemId=x".into()).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn a_session_shows_its_item_and_its_added_users(app: Application) -> laravel::Result<()> {
    let (mut me, other) = (User::factory().create().await?, User::factory().create().await?);
    // Attaching another user takes an administrator.
    update!(me { is_admin: true }).await?;
    let (token, mine) = session(&app, &me, "a").await;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let list = |app: &Application| app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    app.post(format!("/Sessions/Viewing?itemId={}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    list(&app).await.assert_ok().assert_json_path("0.NowViewingItem.Name", "Heat");

    app.post(format!("/Sessions/{mine}/User/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert_eq!(list(&app).await.assert_ok().json()[0]["AdditionalUsers"][0]["UserName"], other.name);

    app.delete(format!("/Sessions/{mine}/User/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert_eq!(list(&app).await.assert_ok().json()[0]["AdditionalUsers"], json!([]));
    Ok(())
}

#[laravel::test]
async fn a_session_shows_the_queue_its_progress_reports(app: Application) -> laravel::Result<()> {
    let me = User::factory().create().await?;
    let (token, _) = session(&app, &me, "a").await;
    let auth = format!("MediaBrowser Token=\"{token}\"");
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Sessions/Viewing?itemId={id}")).header("authorization", auth.clone()).await.assert_no_content();
    let queue = json!([{ "Id": id, "PlaylistItemId": "p1" }, { "Id": id, "PlaylistItemId": "p2" }]);
    app.post("/Sessions/Playing/Progress").header("authorization", auth.clone())
        .json(json!({ "ItemId": id, "PositionTicks": 0, "NowPlayingQueue": queue, "PlaylistItemId": "p1" })).await.assert_no_content();

    let sessions = app.get("/Sessions").header("authorization", auth).await.assert_ok().json();
    assert_eq!(sessions[0]["NowPlayingQueue"].as_array().unwrap().len(), 2);
    assert_eq!(sessions[0]["PlaylistItemId"], "p1");
    Ok(())
}

#[laravel::test]
async fn a_paused_session_keeps_the_time_it_paused(app: Application) -> laravel::Result<()> {
    let me = User::factory().create().await?;
    let (token, session) = session(&app, &me, "a").await;
    let auth = format!("MediaBrowser Token=\"{token}\"");
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let report = |paused: bool| app.post("/Sessions/Playing/Progress").header("authorization", auth.clone()).json(json!({ "ItemId": movie.id.simple().to_string(), "IsPaused": paused }));
    let paused_at = || async { app::jellyfin::api::remote::session_state(&[session.parse().unwrap()]).await.unwrap().3[0].as_ref().unwrap().paused_at };

    report(true).await.assert_no_content();
    let first = paused_at().await.expect("paused");
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    report(true).await.assert_no_content();
    assert_eq!(paused_at().await, Some(first), "a second paused report keeps the first time");
    report(false).await.assert_no_content();
    assert_eq!(paused_at().await, None);
    app::jellyfin::api::remote::stop_inactive().await?;
    Ok(())
}

#[laravel::test]
async fn session_commands_are_checked_before_they_are_sent(app: Application) -> laravel::Result<()> {
    let me = User::factory().create().await?;
    let (token, mine) = session(&app, &me, "a").await;
    let post = |path: String| app.post(path).header("authorization", format!("MediaBrowser Token=\"{token}\""));
    post(format!("/Sessions/{mine}/Playing?itemIds=0123456789abcdef0123456789abcdef")).await.assert_bad_request();
    post(format!("/Sessions/{mine}/Playing?playCommand=Nope&itemIds=")).await.assert_bad_request();
    post(format!("/Sessions/{mine}/Playing/Nope")).await.assert_bad_request();
    post(format!("/Sessions/{mine}/System/Nope")).await.assert_bad_request();
    post(format!("/Sessions/{mine}/Viewing?itemId=x")).await.assert_bad_request();
    post("/Sessions/Viewing".into()).await.assert_bad_request();
    // Attaching another user takes an administrator.
    let other = User::factory().create().await?;
    post(format!("/Sessions/{mine}/User/{}", other.id.simple())).await.assert_forbidden();
    // The primary user of a session is never an additional one.
    post(format!("/Sessions/{mine}/User/{}", me.id.simple())).await.assert_bad_request();
    post(format!("/Sessions/{mine}/User/{}", me.id.simple())).await.assert_bad_request();
    Ok(())
}
