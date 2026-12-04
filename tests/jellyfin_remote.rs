use app::models::{Item, Library, User};
use laravel::model::create;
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
    let (me, other) = (User::factory().create().await?, User::factory().create().await?);
    let (token, mine) = session(&app, &me, "a").await;
    let (_, theirs) = session(&app, &other, "b").await;
    let post = |path: String| app.post(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    post(format!("/Sessions/{mine}/Playing/Pause")).await.assert_no_content();
    post(format!("/Sessions/{mine}/Playing?itemIds=0123456789abcdef0123456789abcdef")).await.assert_no_content();
    post(format!("/Sessions/{mine}/Command")).json(serde_json::json!({ "Name": "GoHome" })).await.assert_no_content();
    post(format!("/Sessions/{mine}/Message")).json(serde_json::json!({ "Text": "Salut" })).await.assert_no_content();
    post(format!("/Sessions/{theirs}/Playing/Pause")).await.assert_forbidden();
    post("/Sessions/999999/System/GoHome".into()).await.assert_not_found();
    post("/Sessions/Viewing?itemId=x".into()).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn a_session_shows_its_item_and_its_added_users(app: Application) -> laravel::Result<()> {
    let (me, other) = (User::factory().create().await?, User::factory().create().await?);
    let (token, mine) = session(&app, &me, "a").await;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let list = |app: &Application| app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    app.post(format!("/Sessions/Viewing?itemId={}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    list(&app).await.assert_ok().assert_json_path("0.NowViewingItem.Name", "Heat");

    app.post(format!("/Sessions/{mine}/User/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert_eq!(list(&app).await.assert_ok().json()[0]["AdditionalUsers"][0]["UserName"], other.name);

    app.delete(&format!("/Sessions/{mine}/User/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert_eq!(list(&app).await.assert_ok().json()[0]["AdditionalUsers"], json!([]));
    Ok(())
}
