use larafin_db::{Item, Library, User, UserItem};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_user_signs_in_browses_and_resumes(app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    larafin_extensions::unload_all().await;
    larafin_extensions::load_all().await?;
    let user = User::factory().create().await?;
    app.get("/web").await.assert_redirect_to("/web/login");
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "wrong")]).await.assert_guest();
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "")]).await.assert_guest();
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "password")]).await.assert_redirect_to("/web").assert_authenticated_as(&user);

    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000 }).await?;
    movie.save_media(larafin_db::Stored::default()).await?;
    app.post(format!("/web/items/{}/progress", movie.id)).acting_as(&user).json(serde_json::json!({ "position_seconds": 600 })).await.assert_no_content();

    let home = app.get("/web").acting_as(&user).await;
    let page = home.assert_inertia();
    page.component("Home").equals("api.user_id", user.id.simple().to_string());
    let sent = page.prop("sent").expect("the home page comes with what it shows first");
    assert_eq!(sent["user"]["Id"], user.id.simple().to_string());
    assert!(sent["display"].is_object());
    assert_eq!(sent["views"]["Items"][0]["Name"], "Films");
    let token = page.prop("api.token").and_then(|t| t.as_str()).expect("the page gets an API token").to_owned();
    app.get(format!("/users/{}/items/resume", user.id.simple())).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().assert_json_path("Items.0.Name", "Heat");
    // pages and API answers over 1 KiB leave compressed when the client accepts it
    app.get("/web").acting_as(&user).header("accept-encoding", "br").await.assert_ok().assert_header("content-encoding", "br");
    let item = app.get(format!("/web/items/{}", movie.id)).acting_as(&user).await;
    let page = item.assert_inertia();
    page.component("Item").equals("id", movie.id.simple().to_string());
    let sent = page.prop("sent").expect("the item page comes with what it shows first");
    assert_eq!(sent["item"]["Name"], "Heat");
    assert!(sent["similar"]["Items"].is_array());
    // a visit from inside the app goes without: the page has it from its preload
    page.reload().await.equals("sent", serde_json::json!({}));
    app.get(format!("/web/items/{}/play", movie.id)).acting_as(&user).await.assert_inertia().component("Player")
        .equals("position_seconds", 600);
    app.get("/web/search?q=hea").acting_as(&user).await.assert_inertia().component("Search").equals("q", "hea");
    app.get("/web/queue").acting_as(&user).await.assert_inertia().component("Queue");
    app.get("/web/lyrics").acting_as(&user).await.assert_inertia().component("Lyrics");
    app.get("/web/extensions/sleep-timer/").acting_as(&user).await.assert_inertia().component("Extension").equals("path", "");
    app.get("/web/extensions/sleep-timer/callback").acting_as(&user).await.assert_inertia().component("Extension").equals("path", "callback");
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
async fn an_extension_page_is_not_found_while_the_extension_is_off(app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    larafin_extensions::unload_all().await;
    larafin_extensions::load_all().await?;
    let user = User::factory().create().await?;
    larafin_extensions::set_enabled("badges", false).await?;
    app.get("/web/extensions/badges/").acting_as(&user).await.assert_not_found();
    app.get("/web/extensions/badges/callback").acting_as(&user).await.assert_not_found();
    app.get("/web/extensions/nope/").acting_as(&user).await.assert_not_found();
    larafin_extensions::set_enabled("badges", true).await?;
    app.get("/web/extensions/badges/").acting_as(&user).await.assert_inertia().component("Extension");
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

#[laravel::test]
async fn the_web_player_keeps_to_the_user_libraries(app: Application) -> laravel::Result<()> {
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let movie = create!(Item { library_id: films.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    let mut user = User::factory().create().await?;
    let policy = larafin_db::UserPolicy { enable_all_folders: false, enabled_folders: vec![shows.id.simple().to_string()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let id = movie.id.simple();
    for path in ["play", "stream", "hls/main.m3u8", "hls/0", "live.m3u8"] {
        app.get(format!("/web/items/{id}/{path}")).acting_as(&user).await.assert_not_found();
    }
    app.post(format!("/web/items/{id}/progress")).acting_as(&user).json(serde_json::json!({ "position_seconds": 10 })).await.assert_not_found();
    assert!(UserItem::first_where(UserItem::item_id.eq(movie.id)).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn the_player_remembers_its_tracks_unless_the_user_asked_not_to(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000 }).await?;
    let tracks = || async { UserItem::first_where(UserItem::item_id.eq(movie.id)).await.map(|r| r.map(|r| (r.audio_stream_index, r.subtitle_stream_index))) };
    let progress = |user: &User, body: serde_json::Value| app.post(format!("/web/items/{}/progress", movie.id)).acting_as(user).json(body);
    progress(&user, serde_json::json!({ "position_seconds": 10, "audio_stream_index": 2, "subtitle_stream_index": 3 })).await.assert_no_content();
    assert_eq!(tracks().await?, Some((Some(2), Some(3))));
    // -1 is "no subtitles", a choice like another; a report without tracks keeps the last.
    progress(&user, serde_json::json!({ "position_seconds": 20, "subtitle_stream_index": -1 })).await.assert_no_content();
    assert_eq!(tracks().await?, Some((Some(2), Some(-1))));
    // A stop does not touch the tracks.
    progress(&user, serde_json::json!({ "position_seconds": 30, "stopped": true, "audio_stream_index": 5 })).await.assert_no_content();
    assert_eq!(tracks().await?, Some((Some(2), Some(-1))));
    // Not remembering subtitles: reporting one clears both.
    let configuration = larafin_db::UserConfiguration { remember_subtitle_selections: false, ..Default::default() };
    laravel::model::update!(user { configuration: Some(larafin_db::LazyJson::from(configuration)) }).await?;
    progress(&user, serde_json::json!({ "position_seconds": 40, "audio_stream_index": 1, "subtitle_stream_index": 4 })).await.assert_no_content();
    assert_eq!(tracks().await?, Some((None, None)));
    // Not remembering a kind keeps it empty while the other is stored.
    progress(&user, serde_json::json!({ "position_seconds": 50, "audio_stream_index": 1 })).await.assert_no_content();
    assert_eq!(tracks().await?, Some((Some(1), None)));
    Ok(())
}
