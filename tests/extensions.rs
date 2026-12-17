use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use app::extensions::{self, Caller, HostRequest};
use app::jobs::refresh_item::merge_metadata;
use app::models::{Item, LazyJson, Library, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const MANIFEST: &str = r#"{
    "id": "hello", "name": "Hello", "version": "1.0.0", "api": 1,
    "permissions": ["segments", "auth", "mail", "api"], "hooks": ["routes", "segments", "subtitles", "playback", "auth", "login", "lyrics", "metadata"], "mounts": ["/hello_mount"],
    "settings": [{ "key": "greeting", "label": "Greeting", "kind": "text", "default": "hi" }, { "key": "password", "label": "Password", "kind": "secret", "default": "" }]
}"#;

fn extensions_app() -> Application {
    // Each app its own folder: the tests build theirs before they take the turn.
    static APPS: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("extensions-{}-{}", std::process::id(), APPS.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("hello")).unwrap();
    std::fs::write(root.join("hello/extension.json"), MANIFEST).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm"), root.join("hello/server.wasm")).unwrap();
    std::fs::write(root.join("hello/client.js"), "export default () => {}").unwrap();
    std::fs::write(root.join("hello/lang.en.yml"), "greeting: \"Hello {name}\"\n").unwrap();
    std::fs::write(root.join("hello/lang.fr.yml"), "greeting: \"Bonjour {name}\"\n").unwrap();
    std::fs::create_dir_all(root.join("watch")).unwrap();
    std::fs::write(root.join("watch/extension.json"), r#"{ "id": "watch", "name": "Watch", "version": "1.0.0", "api": 1, "settings": [{ "key": "tmdb_key", "label": "TMDB", "kind": "secret", "default": "", "default_from": "tmdb_key" }] }"#).unwrap();
    // Needs a service of its own: off until the admin turns it on.
    std::fs::create_dir_all(root.join("standby")).unwrap();
    std::fs::write(root.join("standby/extension.json"), r#"{ "id": "standby", "name": "Standby", "version": "1.0.0", "api": 1, "disabled_by_default": true, "external_ids": [{ "key": "Tvmaze", "name": "TVmaze", "url": "https://www.tvmaze.com/shows/{id}", "types": ["Series"] }] }"#).unwrap();
    std::fs::create_dir_all(root.join("anime")).unwrap();
    std::fs::write(root.join("anime/extension.json"), r#"{ "id": "anime", "name": "Anime", "version": "1.0.0", "api": 1, "external_ids": [{ "key": "AniList", "name": "AniList", "url": "https://anilist.co/anime/{id}", "types": ["Series", "Movie"] }] }"#).unwrap();
    // Mounts: a kernel path is refused, and a second holder of hello's mount (loaded after it) too.
    std::fs::create_dir_all(root.join("users-mount")).unwrap();
    std::fs::write(root.join("users-mount/extension.json"), r#"{ "id": "users-mount", "name": "Users", "version": "1.0.0", "api": 1, "mounts": ["/Users"] }"#).unwrap();
    std::fs::create_dir_all(root.join("twin")).unwrap();
    std::fs::write(root.join("twin/extension.json"), r#"{ "id": "twin", "name": "Twin", "version": "1.0.0", "api": 1, "mounts": ["/hello_mount"] }"#).unwrap();
    let app = app::testing::configure().with_envs([("EXTENSIONS_ROOT", root.to_str().unwrap())]).create();
    app
}

async fn lyrics_and_tags(app: &Application, root: &str, guest: &str, library: laravel::str::Uuid) -> laravel::Result<()> {
    let track = create!(Item { library_id: library, kind: "Audio", name: "Song", sort_name: "Song" }).await?;
    let lyrics = app.get(format!("/Audio/{}/Lyrics", track.id.simple())).header("authorization", guest).await;
    lyrics.assert_ok();
    assert_eq!((lyrics.json()["Lyrics"][0]["Text"].as_str(), lyrics.json()["Lyrics"][0]["Start"].as_i64()), (Some("hello"), Some(10_000_000)));
    app.post(format!("/Items/{}/Refresh", track.id.simple())).header("authorization", root).await.assert_no_content();
    let shown = app.get(format!("/Items/{}", track.id.simple())).header("authorization", guest).await;
    assert_eq!(shown.json()["Tags"], json!(["from-hello"]));
    assert_eq!(shown.json()["CriticRating"].as_f64(), Some(87.0));
    Ok(())
}

async fn token(app: &Application, name: &str) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": name, "Pw": "password" })).await;
    format!(r#"MediaBrowser Token="{}""#, login.json()["AccessToken"].as_str().unwrap())
}

// One test: the loaded extensions are a process-wide registry.
#[laravel::test(app = extensions_app)]
async fn an_extension_answers_its_routes_keeps_its_data_and_detects_segments(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    // The router is process-wide: point it at this test's app only once it holds the turn.
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let hello = extensions::get("hello").expect("loaded");
    assert_eq!(hello.error, None);
    assert!(hello.enabled);
    let standby = extensions::get("standby").expect("loaded");
    assert_eq!((standby.error.as_deref(), standby.enabled), (None, false));
    extensions::set_enabled("standby", true).await?;
    assert!(extensions::get("standby").expect("loaded").enabled);
    let (root, guest) = (token(&app, "root").await, token(&app, "guest").await);

    // Its route runs as the caller, with the store and the settings' defaults.
    let first = app.get("/extensions/hello/api/echo?name=a%20b").header("authorization", &guest).await;
    first.assert_ok().assert_header("content-type", "application/json");
    assert_eq!(first.json()["name"], "a b");
    assert_eq!(first.json()["calls"], 1);
    assert_eq!(first.json()["settings"], r#"{"greeting":"hi","password":""}"#);
    let second = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(second.json()["calls"], 2);
    assert!(second.json()["user"].as_str().is_some_and(|u| u.len() == 32));
    app.get("/extensions/hello/api/echo").await.assert_status(401);

    // Its cache entries live in larafin's cache, under keys of its own.
    let cached = |app: &Application, guest: &str| app.get("/extensions/hello/api/cached").header("authorization", guest);
    assert_eq!(cached(&app, &guest).await.text(), "none");
    assert_eq!(cached(&app, &guest).await.text(), "yes");

    // Its host tools: the admin flag, the counter, the cache, the locks, the throttle, and the wait for a turn (refused past its
    // deadline, else given once the window passes).
    let tools = |app: &Application, token: &str| app.get("/extensions/hello/api/tools").header("authorization", token);
    assert_eq!(tools(&app, &guest).await.text(), "false|2|true|false|true|false|true|true|1|true|false|true");
    assert!(tools(&app, &guest).await.text().starts_with("false|4|false|false|"));
    assert!(tools(&app, &root).await.text().starts_with("true|"));
    assert_eq!(app.get("/extensions/hello/api/user").header("authorization", &guest).await.text(), "guest|guest");
    assert_eq!(app.get("/extensions/hello/api/binary").header("authorization", &guest).await.text(), "guest");
    // Any client may ask for MessagePack, not only an extension.
    let packed = app.get("/Users/Me").header("authorization", &guest).header("accept", "application/msgpack").await;
    packed.assert_ok().assert_header("content-type", "application/msgpack").assert_header("vary", "accept");
    assert!(packed.text().contains("guest") && !packed.text().starts_with('{'));
    app.get("/Users/Me").header("authorization", &guest).await.assert_header("content-type", "application/json");
    let me = app.get("/extensions/hello/api/me").header("authorization", &guest).await;
    me.assert_ok();
    assert!(me.text().contains("guest"));
    assert_eq!(laravel::cache::get::<String>("extension:hello:seen").await?.as_deref(), Some("yes"));
    assert_eq!(laravel::cache::get::<String>("seen").await?, None);

    // Only an administrator lists and configures it.
    app.get("/extensions").header("authorization", &guest).await.assert_status(403);
    let listed = app.get("/extensions").header("authorization", &root).await.json();
    let hello_listed = listed.as_array().unwrap().iter().find(|e| e["id"] == "hello").unwrap();
    assert_eq!(hello_listed["values"]["greeting"], "hi");
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo", "unknown": 1 } })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"yo","password":""}"#);

    // A value saved empty keeps the default.
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": null } })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"hi","password":""}"#);
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo" } })).await.assert_status(204);

    // A secret: null keeps it, clear erases it (a non-secret key in clear is ignored).
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "password": "s3cret" } })).await.assert_status(204);
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo", "password": null } })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"yo","password":"s3cret"}"#);
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo", "password": "" }, "clear": ["password", "greeting"] })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"yo","password":""}"#);
    let listed = app.get("/extensions").header("authorization", &root).await.json();
    let hello_listed = listed.as_array().unwrap().iter().find(|e| e["id"] == "hello").unwrap();
    assert_eq!(hello_listed["filled"], json!([]));
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo" } })).await.assert_status(204);

    // Its web client reads the settings, never a secret one.
    let public = app.get("/extensions/hello/settings").header("authorization", &guest).await;
    assert_eq!(public.json()["greeting"], "yo");

    // Its web client is served for good, under the version the pages share.
    let script = app.get("/extensions/hello/1/client.js").await;
    script.assert_ok();
    assert!(script.header("cache-control").is_some_and(|c| c.contains("immutable")));
    app.get("/extensions/hello/1/server.wasm").await.assert_status(404);
    app.get("/extensions/hello/1/missing.js").await.assert_status(404);

    // A route that never returns is stopped by its budget.
    let started = Instant::now();
    let spin = HostRequest { method: "GET".into(), path: "/spin".into(), query: String::new(), headers: Vec::new(), body: Vec::new(), user: None };
    let extensions::calls::Answer::Whole(stopped) = extensions::calls::handle_within(hello.clone(), Caller::default(), spin, Duration::from_millis(200), Duration::from_secs(30)).await else {
        panic!("the spin is not streamed")
    };
    assert_eq!(stopped.status, 500);
    assert!(started.elapsed() < Duration::from_secs(5));

    // Its segments reach Jellyfin's `/MediaSegments`.
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", path: "movies/heat.mkv" }).await?;
    assert_eq!(extensions::calls::detect_segments(&film).await?, 1);
    let segments = app.get(format!("/MediaSegments/{}", film.id.simple())).header("authorization", &guest).await;
    segments.assert_ok();
    assert_eq!(segments.json()["Items"][0]["Type"], "Intro");
    assert_eq!(segments.json()["Items"][0]["StartTicks"], 10_000_000);
    assert_eq!(segments.json()["Items"][0]["EndTicks"], 25_000_000);
    let none = app.get(format!("/MediaSegments/{}?includeSegmentTypes=Outro", film.id.simple())).header("authorization", &guest).await;
    assert_eq!(none.json()["TotalRecordCount"], 0);

    // Its subtitles are found, then downloaded as an external track in the searched language.
    let found = app.get(format!("/Items/{}/RemoteSearch/Subtitles/fre", film.id.simple())).header("authorization", &root).await;
    found.assert_ok();
    assert_eq!((found.json()[0]["ProviderName"].as_str(), found.json()[0]["Name"].as_str()), (Some("Hello"), Some("Heat.srt")));
    let id = found.json()[0]["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Items/{}/RemoteSearch/Subtitles/{id}", film.id.simple())).header("authorization", &root).await.assert_status(204);
    let track = Item::query().with(Item::media).find(film.id).await?.unwrap().media_data().unwrap().streams.iter().find(|s| s.kind == "Subtitle").cloned().expect("downloaded");
    assert_eq!((track.language.as_deref(), track.codec.as_deref(), track.is_external), (Some("fre"), Some("srt"), true));

    // Its playback decision refuses the stream.
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "stop" } })).await.assert_status(204);
    let refused = app.post(format!("/Items/{}/PlaybackInfo", film.id.simple())).header("authorization", &guest).json(json!({})).await;
    assert_eq!(refused.json()["ErrorCode"], "RateLimitExceeded");
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo" } })).await.assert_status(204);

    // Its password check decides before the account's own password; it signs a browser in from its login pages.
    let device = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d2", Version="1""#;
    let sign_in = |pw: &'static str| app.post("/Users/AuthenticateByName").header("authorization", device).json(json!({ "Username": "guest", "Pw": pw }));
    sign_in("directory-yes").await.assert_ok();
    sign_in("directory-no").await.assert_status(401);
    sign_in("password").await.assert_ok();
    let guest_user = User::named("guest").await?.unwrap();
    app.post("/web/login").form([("name", "guest"), ("password", "directory-no")]).await.assert_guest();
    app.get(format!("/web/login/hello/start?user={}", guest_user.id.simple())).await.assert_redirect_to("/web").assert_authenticated_as(&guest_user);
    app.get("/web/login/hello/echo").await.assert_guest();
    app.get("/web/login/nobody/start").await.assert_status(404);

    // Its lyrics fill a track without any, and its metadata tags the track at a refresh (boxed: the body's stack is small).
    Box::pin(lyrics_and_tags(&app, &root, &guest, library.id)).await?;

    // Turned off, it answers nothing.
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "enabled": false })).await.assert_status(204);
    app.get("/extensions/hello/api/echo").header("authorization", &guest).await.assert_status(404);
    drop(admin);
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn a_secret_setting_is_never_sent_back_and_stays_when_left_empty(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let root = token(&app, "root").await;
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "password": "s3cret" } })).await.assert_status(204);
    let listed = app.get("/extensions").header("authorization", &root).await.json();
    let hello = listed.as_array().unwrap().iter().find(|e| e["id"] == "hello").unwrap();
    assert_eq!((&hello["values"]["password"], &hello["filled"]), (&json!(""), &json!(["password"])));
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "password": "", "greeting": "yo" } })).await.assert_status(204);
    let kept = extensions::settings("hello").await?;
    assert_eq!((kept["password"].as_str(), kept["greeting"].as_str()), (Some("s3cret"), Some("yo")));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn the_client_list_carries_public_settings_only(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let root = token(&app, "root").await;
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "password": "s3cret", "greeting": "yo" } })).await.assert_status(204);
    let listed = serde_json::to_value(extensions::clients(Some("en")).await?)?;
    let hello = listed.as_array().unwrap().iter().find(|c| c["id"] == "hello").unwrap();
    assert_eq!(hello["settings"], json!({ "greeting": "yo" }));
    assert_eq!(hello["strings"], json!({ "en": { "greeting": "Hello {name}" } }));
    assert_eq!(hello["texts"].as_array().unwrap().len(), 2);
    let listed = serde_json::to_value(extensions::clients(Some("de")).await?)?;
    let hello = listed.as_array().unwrap().iter().find(|c| c["id"] == "hello").unwrap();
    assert_eq!(hello["strings"], json!({}));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn an_empty_tmdb_key_takes_the_servers_and_is_neither_shown_nor_saved(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let root = token(&app, "root").await;
    let server_key = laravel::config().section::<app::config::services::Tmdb>().key.clone();
    assert_eq!(extensions::host_settings("watch").await?["tmdb_key"], json!(server_key));
    let listed = app.get("/extensions").header("authorization", &root).await;
    let watch = listed.json().as_array().unwrap().iter().find(|e| e["id"] == "watch").unwrap().clone();
    assert_eq!((watch["values"]["tmdb_key"].as_str(), &watch["filled"]), (Some(""), &json!([])));
    assert_eq!(app.get("/extensions/watch/settings").header("authorization", &root).await.json(), json!({}));
    app.post("/extensions/watch").header("authorization", &root).json(json!({ "values": { "tmdb_key": "" } })).await.assert_status(204);
    let stored: serde_json::Value = serde_json::from_slice(&extensions::value("watch", extensions::SETTINGS).await?.unwrap())?;
    assert_eq!(stored["tmdb_key"], json!(""));
    app.post("/extensions/watch").header("authorization", &root).json(json!({ "values": { "tmdb_key": "mine" } })).await.assert_status(204);
    assert_eq!(extensions::host_settings("watch").await?["tmdb_key"], json!("mine"));
    Ok(())
}

// Shares the process-wide registry with the test above.
#[laravel::test(app = extensions_app)]
async fn a_route_sends_mail_to_a_valid_address_only(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    // The router is process-wide: point it at this test's app only once it holds the turn.
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;
    let mail = laravel::mail::fake();

    // The testing app sends with the `log` mailer, which refuses: a valid address gets that refusal, an invalid one the address check first.
    let refused = app.get("/extensions/hello/api/mail").header("authorization", &guest).await;
    refused.assert_status(400);
    assert_eq!(refused.text(), "no mail transport configured");

    let invalid = app.get("/extensions/hello/api/mail?to=nobody").header("authorization", &guest).await;
    invalid.assert_status(400);
    assert!(invalid.text().contains("is not an e-mail address"));
    mail.assert_sent_times::<laravel::mail::Message>(0);
    // Hello also supplies lyrics: off again, as the registry is shared by the whole suite.
    extensions::set_enabled("hello", false).await?;
    Ok(())
}

#[tokio::test]
async fn json_answers_messagepack_only_in_process() {
    use laravel::http::IntoResponse;

    let value = json!({"Name": "x"});
    let answer = app::http::BINARY.scope(true, async { app::http::Json(value.clone()).into_response() }).await.into_http();
    assert_eq!(answer.headers()["content-type"], "application/msgpack");
    let bytes = laravel::axum::body::to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    assert_eq!(rmp_serde::from_slice::<serde_json::Value>(&bytes).unwrap(), value);

    let answer = app::http::Json(value).into_response().into_http();
    assert_eq!(answer.headers()["content-type"], "application/json");

    // The same shape as the JSON the spec describes: ids as text, a stored JSON column transcoded as it reads.
    #[derive(serde::Serialize)]
    struct Shaped {
        id: laravel::str::Uuid,
        stored: app::models::LazyJson<serde_json::Value>,
    }
    let shaped = || Shaped { id: laravel::str::Uuid::nil(), stored: serde_json::from_str(r#"{"a":[1,2.5,"t",null,true]}"#).unwrap() };
    let answer = app::http::BINARY.scope(true, async { app::http::Json(shaped()).into_response() }).await.into_http();
    let bytes = laravel::axum::body::to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    assert_eq!(rmp_serde::from_slice::<serde_json::Value>(&bytes).unwrap(), serde_json::to_value(shaped()).unwrap());
}

#[tokio::test]
async fn an_in_process_call_skips_the_layers_meant_for_the_network() {
    use tower::{Layer, ServiceExt};
    use tower_http::compression::CompressionLayer;
    let answer = tower::service_fn(|_: axum::extract::Request| async { Ok::<_, std::convert::Infallible>(axum::response::IntoResponse::into_response("x".repeat(4096))) });
    let service = extensions::UnlessInProcess(CompressionLayer::new()).layer(answer);
    let request = || axum::extract::Request::builder().header("accept-encoding", "gzip").body(axum::body::Body::empty()).unwrap();
    let outside = service.clone().oneshot(request()).await.unwrap();
    assert_eq!(outside.headers()["content-encoding"], "gzip");
    let mut inside = request();
    inside.extensions_mut().insert(extensions::InProcess);
    let inside = service.oneshot(inside).await.unwrap();
    assert!(inside.headers().get("content-encoding").is_none());
}

#[laravel::test]
async fn an_in_process_call_keeps_the_extension_routes_limits_only(app: Application) -> laravel::Result<()> {
    use tower::ServiceExt;
    let request = || {
        let body = format!(r#"{{"Username":"{}"}}"#, "x".repeat(3 << 20));
        axum::extract::Request::post("/Users/AuthenticateByName").header("content-type", "application/json").header("content-length", body.len()).body(axum::body::Body::from(body)).unwrap()
    };
    assert_eq!(app.clone().into_router().oneshot(request()).await.unwrap().status(), 413);
    let mut inside = request();
    extensions::in_process_marks(&mut inside);
    assert_ne!(app.clone().into_router().oneshot(inside).await.unwrap().status(), 413);
    Ok(())
}

// Shares the process-wide registry with the tests above.
#[laravel::test(app = extensions_app)]
async fn an_extension_calls_an_authenticated_route_as_its_caller(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;

    // Each authenticated call stamps LastActivityDate: the rest of the body is what must match.
    let without_activity = |mut body: serde_json::Value| {
        body.as_object_mut().unwrap().remove("LastActivityDate");
        body
    };
    let direct = app.get("/Users/Me").header("authorization", &guest).await;
    direct.assert_ok();
    let through = app.get("/extensions/hello/api/me").header("authorization", &guest).await;
    through.assert_ok();
    assert_eq!(without_activity(through.json()), without_activity(direct.json()));
    app.get("/extensions/hello/api/me").await.assert_status(401);
    extensions::set_enabled("hello", false).await?;
    Ok(())
}

#[laravel::test]
async fn an_in_process_call_is_authenticated_like_any_other(app: Application) -> laravel::Result<()> {
    use tower::ServiceExt;
    create!(User { name: "guest", password: "password" }).await?;
    let guest = token(&app, "guest").await;
    let inside = |authorization: Option<&str>| {
        let mut request = axum::extract::Request::get("/Users/Me");
        if let Some(value) = authorization {
            request = request.header("authorization", value);
        }
        let mut request = request.body(axum::body::Body::empty()).unwrap();
        extensions::in_process_marks(&mut request);
        request
    };
    let answer = app.clone().into_router().oneshot(inside(Some(&guest))).await.unwrap();
    assert_eq!(answer.status(), 200);
    let body: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(answer.into_body(), usize::MAX).await.unwrap()).unwrap();
    let direct = app.get("/Users/Me").header("authorization", &guest).await.json();
    assert_eq!((body["Name"].clone(), body["Id"].clone()), (direct["Name"].clone(), direct["Id"].clone()));
    assert_eq!(body["Name"], "guest");
    for authorization in [None, Some(r#"MediaBrowser Token="not-a-session""#)] {
        let answer = app.clone().into_router().oneshot(inside(authorization)).await.unwrap();
        assert_eq!(answer.status(), 401);
    }
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn an_instance_serves_the_next_calls_unless_its_call_failed(_app: Application) -> laravel::Result<()> {
    let manifest: extensions::Manifest = serde_json::from_str(MANIFEST)?;
    let wasm = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm");
    // Out of the registry: no event reaches it while it is counted.
    let server = extensions::Server::compile(wasm.into(), &manifest, Default::default()).await.map_err(laravel::Error::msg)?;
    let get = |path: &str| HostRequest { method: "GET".into(), path: path.into(), query: String::new(), headers: Vec::new(), body: Vec::new(), user: None };
    // Ready from load: the calls never instantiate, the pool keeps one more than they ran at once.
    assert_eq!((server.idle(), server.instantiated()), (1, 1));
    for _ in 0..3 {
        let mut lease = server.instance(Caller::default(), Some(Duration::from_secs(5))).await.unwrap();
        assert_eq!(lease.call_handle(&get("/cached")).await.unwrap().status, 200);
    }
    settle(&server).await;
    assert_eq!((server.idle(), server.instantiated()), (2, 2));
    let mut lease = server.instance(Caller::default(), Some(Duration::from_millis(200))).await.unwrap();
    let failed = tokio::time::timeout(Duration::from_secs(2), lease.call_handle(&get("/spin"))).await.map_or(true, |answer| answer.is_err());
    assert!(failed);
    drop(lease);
    // The instance it stopped is replaced, never lent again.
    settle(&server).await;
    assert_eq!((server.idle(), server.instantiated()), (2, 3));
    Ok(())
}

// Shares the process-wide registry with the tests above.
#[laravel::test(app = extensions_app)]
async fn a_route_translates_its_texts_in_the_request_language(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;

    let french = app.get("/extensions/hello/api/translate?name=Ana").header("authorization", &guest).header("accept-language", "fr-FR,fr;q=0.9").await;
    assert_eq!(french.text(), "Bonjour Ana|absent");
    let english = app.get("/extensions/hello/api/translate?name=Ana").header("authorization", &guest).header("accept-language", "en-US").await;
    assert_eq!(english.text(), "Hello Ana|absent");
    Ok(())
}

// Shares the process-wide registry with the tests above.
#[laravel::test(app = extensions_app)]
async fn a_mount_answers_its_extension_only_while_enabled(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;

    // A kernel path, and the second holder of a mount, are refused; the first holder keeps it.
    let kernel = extensions::get("users-mount").expect("loaded");
    assert!(!kernel.enabled && kernel.error.as_deref().is_some_and(|e| e.contains("/Users")));
    let twin = extensions::get("twin").expect("loaded");
    assert!(!twin.enabled && twin.error.as_deref().is_some_and(|e| e.contains("already mounted")));

    let answer = app.get("/hello_mount/ping").header("authorization", &guest).await;
    answer.assert_status(200);
    assert_eq!(answer.text(), "hello_mount/ping");
    assert_eq!(app.get("/Hello_Mount/Ping").header("authorization", &guest).await.text(), "Hello_Mount/Ping");
    app.get("/hello_mount/ping").await.assert_status(401);
    let other = app.get("/hello_mountain/ping").header("authorization", &guest).await;
    other.assert_status(404);
    assert_eq!(other.text(), "");

    extensions::set_enabled("hello", false).await?;
    let off = app.get("/hello_mount/ping").header("authorization", &guest).await;
    off.assert_status(404);
    assert_eq!(off.text(), "");
    extensions::set_enabled("hello", true).await?;
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn a_route_streams_its_body_and_the_extension_learns_when_the_client_left(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;
    assert_eq!(app.get("/extensions/hello/api/stream").header("authorization", &guest).await.text(), "one\ntwo\nthree\n");

    // Nobody reads the chunks: the route waits, then its next write fails once the receiver is gone.
    let hello = extensions::get("hello").expect("loaded");
    let request = HostRequest { method: "GET".into(), path: "/stream/many".into(), query: String::new(), headers: Vec::new(), body: Vec::new(), user: None };
    let extensions::calls::Answer::Streamed { mut chunks, .. } = extensions::calls::handle_within(hello.clone(), Caller::default(), request, Duration::from_secs(5), Duration::from_secs(5)).await else {
        panic!("the route is not streamed")
    };
    assert!(matches!(chunks.recv().await, Some(Ok(_))));
    drop(chunks);
    let started = Instant::now();
    while extensions::value("hello", "cut").await?.is_none() {
        assert!(started.elapsed() < Duration::from_secs(5), "the extension never saw the client leave");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // Eight writes a tenth of a second apart outlast the budget (300 ms) and its idle gap; the client waits
    // a second before reading, so the guest is held by a full channel for longer than the idle gap too.
    let began = Instant::now();
    let paced = HostRequest { method: "GET".into(), path: "/stream/paced".into(), query: String::new(), headers: Vec::new(), body: Vec::new(), user: None };
    let extensions::calls::Answer::Streamed { mut chunks, .. } = extensions::calls::handle_within(hello.clone(), Caller::default(), paced, Duration::from_millis(300), Duration::from_millis(300)).await else {
        panic!("the route is not streamed")
    };
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut body = String::new();
    while let Some(chunk) = chunks.recv().await {
        body.push_str(std::str::from_utf8(&chunk.expect("the stream was cut")).unwrap());
    }
    assert_eq!(body, (0..8).map(|i| format!("tick {i}\n")).collect::<String>());
    assert!(began.elapsed() > Duration::from_millis(800));

    // One chunk, then silence: the stream is cut once the idle gap (300 ms) has passed.
    let stall = HostRequest { method: "GET".into(), path: "/stream/stall".into(), query: String::new(), headers: Vec::new(), body: Vec::new(), user: None };
    let extensions::calls::Answer::Streamed { mut chunks, .. } = extensions::calls::handle_within(hello.clone(), Caller::default(), stall, Duration::from_secs(5), Duration::from_millis(300)).await else {
        panic!("the route is not streamed")
    };
    assert!(matches!(chunks.recv().await, Some(Ok(_))));
    assert!(matches!(chunks.recv().await, Some(Err(error)) if error.contains("wrote nothing")));
    app.get("/extensions/hello/api/cached").header("authorization", &guest).await.assert_ok();
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn the_brief_sent_to_a_hook_carries_the_genres_of_the_item(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", path: "movies/heat.mkv" }).await?;
    let drama = create!(app::models::Genre { name: "Drama" }).await?;
    film.genres().attach(&drama).await?;
    let brief = serde_json::to_value(extensions::calls::brief(&film).await?)?;
    assert_eq!(brief["Genres"], json!(["Drama"]));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn the_brief_of_a_track_carries_its_artists_and_its_album(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    let artist = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Daft Punk", sort_name: "Daft Punk" }).await?;
    let album = create!(Item {
        library_id: library.id, parent_id: Some(artist.id), kind: "MusicAlbum", name: "Random Access Memories", sort_name: "Random Access Memories",
        album_artist_list: Some(LazyJson::from(vec!["Daft Punk".to_owned()])),
    })
    .await?;
    let track = create!(Item {
        library_id: library.id, parent_id: Some(album.id), kind: "Audio", name: "Get Lucky", sort_name: "Get Lucky",
        artists: Some(LazyJson::from(vec!["Daft Punk".to_owned(), "Pharrell Williams".to_owned()])),
    })
    .await?;
    let brief = serde_json::to_value(extensions::calls::brief(&track).await?)?;
    assert_eq!(brief["Artists"], json!(["Daft Punk", "Pharrell Williams"]));
    assert_eq!(brief["AlbumArtist"], json!("Daft Punk"));
    assert_eq!(brief["Album"], json!("Random Access Memories"));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn an_extension_fills_only_what_the_item_lacks(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Anime", kind: "tvshows", paths: laravel::db::Json(vec!["anime".into()]) }).await?;
    let mut show = create!(Item {
        library_id: library.id, kind: "Series", name: "Frieren", sort_name: "Frieren", path: "anime/frieren",
        overview: Some("Synopsis TMDB".to_owned()), community_rating: Some(8.5),
        provider_ids: Some(LazyJson::from(BTreeMap::from([("Imdb".to_owned(), "tt1".to_owned())]))),
    })
    .await?;
    let fields = json!({ "Overview": "AniList synopsis", "CommunityRating": 6.1, "Tags": ["Anime"], "ProviderIds": { "AniList": "154587", "Imdb": "tt9" } });
    let mut written = merge_metadata(&mut show, fields.as_object().unwrap()).await?;
    written.sort();
    assert_eq!(written, ["ProviderIds", "Tags"]);
    assert_eq!(show.overview.as_deref(), Some("Synopsis TMDB"));
    assert_eq!(show.community_rating, Some(8.5));
    assert_eq!(show.tags.as_ref().map(|t| t.value().clone()), Some(vec!["Anime".to_owned()]));
    let ids = show.provider_ids.as_ref().unwrap().value();
    assert_eq!(ids.get("AniList").map(String::as_str), Some("154587"));
    assert_eq!(ids.get("Imdb").map(String::as_str), Some("tt1"));
    let stored = Item::find(show.id).await?.unwrap();
    assert_eq!(stored.overview.as_deref(), Some("Synopsis TMDB"));
    assert_eq!(stored.community_rating, Some(8.5));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn an_active_extension_links_the_provider_ids_it_declares_and_a_disabled_one_does_not(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["shows".into()]) }).await?;
    let ids = BTreeMap::from([("AniList".to_owned(), "145260".to_owned()), ("Tvmaze".to_owned(), "1".to_owned())]);
    let show = create!(Item { library_id: library.id, kind: "Series", name: "Frieren", sort_name: "Frieren", provider_ids: Some(LazyJson::from(ids)) }).await?;
    let guest = token(&app, "guest").await;
    let item = app.get(format!("/Items/{}", show.id.simple())).header("authorization", &guest).await.assert_ok().json();
    assert_eq!(item["ExternalUrls"], json!([{ "Name": "AniList", "Url": "https://anilist.co/anime/145260" }]));
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn a_disabled_by_default_extension_stays_off_without_a_setting(_app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::load_all().await?;
    assert!(!extensions::get("standby").unwrap().enabled);
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn the_migration_turns_on_a_configured_extension_and_keeps_an_off_one_off(_app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::put("standby", extensions::SETTINGS, b"{}".to_vec()).await?;
    extensions::put("hello", extensions::SETTINGS, b"{}".to_vec()).await?;
    extensions::put("hello", ":enabled", b"0".to_vec()).await?;
    laravel::db::transaction(async |tx| extensions::keep_configured_enabled(tx).await).await?;
    assert_eq!(extensions::value("standby", ":enabled").await?, Some(b"1".to_vec()));
    assert_eq!(extensions::value("hello", ":enabled").await?, Some(b"0".to_vec()));
    extensions::load_all().await?;
    assert!(extensions::get("standby").unwrap().enabled);
    assert!(!extensions::get("hello").unwrap().enabled);
    Ok(())
}

#[laravel::test(app = extensions_app)]
async fn an_enabled_row_decides_over_a_configured_extension(_app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::put("standby", extensions::SETTINGS, b"{}".to_vec()).await?;
    extensions::put("standby", ":enabled", b"0".to_vec()).await?;
    extensions::load_all().await?;
    assert!(!extensions::get("standby").unwrap().enabled);
    Ok(())
}

#[test]
fn a_saved_user_data_event_has_its_manifest_name() {
    assert_eq!(extensions::calls::event_name(extensions::EventKind::UserDataSaved), "user-data-saved");
}

/// Waits for the instances prepared off the calls.
async fn settle(server: &extensions::Server) {
    for _ in 0..1000 {
        if server.idle() == 2 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
