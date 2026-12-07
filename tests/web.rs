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
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000 }).await?;
    movie.save_media(app::models::Stored::default()).await?;
    app.post(format!("/web/items/{}/progress", movie.id)).acting_as(&user).json(serde_json::json!({ "position_seconds": 600 })).await.assert_no_content();

    let home = app.get("/web").acting_as(&user).await;
    let page = home.assert_inertia();
    page.component("Home").equals("api.user_id", user.id.simple().to_string());
    let preloaded = page.prop("preloaded").expect("the home page brings its first answers");
    assert_eq!(preloaded[format!("/Users/{}", user.id.simple()).as_str()]["Id"], user.id.simple().to_string());
    assert!(preloaded["/DisplayPreferences/usersettings?client=emby"].is_object());
    assert_eq!(preloaded[format!("/Users/{}/Views", user.id.simple()).as_str()]["Items"][0]["Name"], "Films");
    let token = page.prop("api.token").and_then(|t| t.as_str()).expect("the page gets an API token").to_owned();
    app.get(format!("/users/{}/items/resume", user.id.simple())).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().assert_json_path("Items.0.Name", "Heat");
    // pages and API answers over 1 KiB leave compressed when the client accepts it
    app.get("/web").acting_as(&user).header("accept-encoding", "br").await.assert_ok().assert_header("content-encoding", "br");
    let item = app.get(format!("/web/items/{}", movie.id)).acting_as(&user).await;
    let page = item.assert_inertia();
    page.component("Item").equals("id", movie.id.simple().to_string());
    // the page brings the API's answers to its first calls, under the URLs it asks them at
    let preloaded = page.prop("preloaded").expect("the item page brings its first answers");
    assert_eq!(preloaded[format!("/Users/{}/Items/{}", user.id.simple(), movie.id.simple()).as_str()]["Name"], "Heat");
    assert!(preloaded[format!("/Items/{}/Similar?limit=12", movie.id.simple()).as_str()]["Items"].is_array());
    app.get(format!("/web/items/{}/play", movie.id)).acting_as(&user).await.assert_inertia().component("Player")
        .equals("position_seconds", 600);
    app.get("/web/search?q=hea").acting_as(&user).await.assert_inertia().component("Search").equals("q", "hea");
    app.get("/web/queue").acting_as(&user).await.assert_inertia().component("Queue");
    app.get("/web/lyrics").acting_as(&user).await.assert_inertia().component("Lyrics");
    let guest = app.get("/web/search").await.status();
    assert_eq!(app.get("/web/queue").await.status(), guest);
    assert_eq!(app.get("/web/lyrics").await.status(), guest);
    app.get("/web/preferences/display").acting_as(&user).await.assert_inertia().component("Preferences").equals("section", "display");
    app.get("/web/preferences/nope").acting_as(&user).await.assert_not_found();
    app.get("/web/livetv/guide").acting_as(&user).await.assert_inertia().component("LiveTv").equals("tab", "guide");
    app.get("/web/livetv/nope").acting_as(&user).await.assert_not_found();
    assert_eq!(UserItem::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_user_without_password_signs_in_from_another_site_frame(app: Application) -> laravel::Result<()> {
    let user = User::factory().state(|u, _| u.password("")).create().await?;
    app.get("/web/login").await.assert_ok().assert_header_missing("x-frame-options");
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "")]).await.assert_redirect_to("/web").assert_authenticated_as(&user);
    // Chrome sends no Lax cookie in another site's frame: over HTTPS, a framed browser's cookies are cross-site.
    let framed = app.get("/web/login").header("x-forwarded-proto", "https").header("sec-fetch-dest", "iframe").header("sec-fetch-site", "cross-site").await;
    let cookies: Vec<&str> = framed.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).collect();
    assert!(cookies.len() >= 2 && cookies.iter().all(|c| c.ends_with("SameSite=None; Secure")), "{cookies:?}");
    let later = app.get("/web/login").header("x-forwarded-proto", "https").header("cookie", "larafin_framed=1").await;
    assert!(later.headers().get_all("set-cookie").iter().all(|v| v.to_str().unwrap_or_default().ends_with("SameSite=None; Secure")));
    let top = app.get("/web/login").header("x-forwarded-proto", "https").await;
    assert!(top.headers().get_all("set-cookie").iter().all(|v| v.to_str().unwrap_or_default().contains("SameSite=Lax")));
    Ok(())
}

#[laravel::test]
async fn the_wizard_replaces_sign_in_until_the_server_is_set_up(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    app.get("/web").await.assert_redirect_to("/web/wizard/start");
    app.get("/web/login").await.assert_redirect_to("/web/wizard/start");
    app.get("/web/wizard/start").await.assert_inertia().component("Wizard/Start");
    app.get("/web/wizard/nope").await.assert_not_found();
    app.post("/Startup/User").json(serde_json::json!({ "Name": "root", "Password": "password" })).await.assert_no_content();
    // The account exists but the wizard goes on, to its library and remote access steps.
    app.get("/web/wizard/remoteaccess").await.assert_inertia().component("Wizard/RemoteAccess");
    app.get("/web").await.assert_redirect_to("/web/login");
    app.post("/Startup/Complete").await.assert_no_content();
    app.get("/web/wizard/start").await.assert_not_found();
    Ok(())
}
