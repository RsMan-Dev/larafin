use app::models::{Item, Library, User, UserItem};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_user_signs_in_browses_and_resumes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/web").await.assert_redirect_to("/web/login");
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "wrong")]).await.assert_guest();
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "")]).await.assert_guest();
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "password")]).await.assert_redirect_to("/web").assert_authenticated_as(&user);

    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000, media: Some(app::models::Stored::default()) }).await?;
    app.post(format!("/web/items/{}/progress", movie.id)).acting_as(&user).json(serde_json::json!({ "position_seconds": 600 })).await.assert_no_content();

    let home = app.get("/web").acting_as(&user).await;
    let page = home.assert_inertia();
    page.component("Home").equals("api.user_id", user.id.simple().to_string());
    let token = page.prop("api.token").and_then(|t| t.as_str()).expect("the page gets an API token").to_owned();
    app.get(format!("/users/{}/items/resume", user.id.simple())).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().assert_json_path("Items.0.Name", "Heat");
    app.get(format!("/web/items/{}", movie.id)).acting_as(&user).await.assert_inertia().component("Item").equals("id", movie.id.simple().to_string());
    app.get(format!("/web/items/{}/play", movie.id)).acting_as(&user).await.assert_inertia().component("Player")
        .equals("position_seconds", 600);
    app.get("/web/search?q=hea").acting_as(&user).await.assert_inertia().component("Search").equals("q", "hea");
    app.get("/web/preferences/display").acting_as(&user).await.assert_inertia().component("Preferences").equals("section", "display");
    app.get("/web/preferences/nope").acting_as(&user).await.assert_not_found();
    assert_eq!(UserItem::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_user_without_password_signs_in_from_another_site_frame(app: Application) -> laravel::Result<()> {
    let user = User::factory().state(|u, _| u.password("")).create().await?;
    app.get("/web/login").await.assert_ok().assert_header_missing("x-frame-options");
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "")]).await.assert_redirect_to("/web").assert_authenticated_as(&user);
    Ok(())
}
