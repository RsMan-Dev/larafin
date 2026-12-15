use std::time::{Duration, Instant};

use app::extensions::{self, Caller, HostRequest};
use app::models::{Item, Library, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const MANIFEST: &str = r#"{
    "id": "hello", "name": "Hello", "version": "1.0.0", "api": 1,
    "permissions": ["segments", "auth", "mail", "api"], "hooks": ["routes", "segments", "subtitles", "playback", "auth", "login", "lyrics", "metadata"],
    "settings": [{ "key": "greeting", "label": "Greeting", "kind": "text", "default": "hi" }]
}"#;

fn extensions_app() -> Application {
    let root = std::env::temp_dir().join(format!("extensions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("hello")).unwrap();
    std::fs::write(root.join("hello/extension.json"), MANIFEST).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm"), root.join("hello/server.wasm")).unwrap();
    std::fs::write(root.join("hello/client.js"), "export default () => {}").unwrap();
    // Needs a service of its own: off until the admin turns it on.
    std::fs::create_dir_all(root.join("standby")).unwrap();
    std::fs::write(root.join("standby/extension.json"), r#"{ "id": "standby", "name": "Standby", "version": "1.0.0", "api": 1, "disabled_by_default": true }"#).unwrap();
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
    assert_eq!(first.json()["settings"], r#"{"greeting":"hi"}"#);
    let second = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(second.json()["calls"], 2);
    assert!(second.json()["user"].as_str().is_some_and(|u| u.len() == 32));
    app.get("/extensions/hello/api/echo").await.assert_status(401);

    // Its cache entries live in larafin's cache, under keys of its own.
    let cached = |app: &Application, guest: &str| app.get("/extensions/hello/api/cached").header("authorization", guest);
    assert_eq!(cached(&app, &guest).await.text(), "none");
    assert_eq!(cached(&app, &guest).await.text(), "yes");

    // Its host tools: the admin flag, the counter, the cache, the locks and the throttle.
    let tools = |app: &Application, token: &str| app.get("/extensions/hello/api/tools").header("authorization", token);
    assert_eq!(tools(&app, &guest).await.text(), "false|2|true|false|true|false|true|true|1");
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
    let listed = app.get("/extensions").header("authorization", &root).await;
    assert_eq!(listed.json()[0]["id"], "hello");
    assert_eq!(listed.json()[0]["values"]["greeting"], "hi");
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": "yo", "unknown": 1 } })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"yo"}"#);

    // A value saved empty keeps the default.
    app.post("/extensions/hello").header("authorization", &root).json(json!({ "values": { "greeting": null } })).await.assert_status(204);
    let echo = app.get("/extensions/hello/api/echo").header("authorization", &guest).await;
    assert_eq!(echo.json()["settings"], r#"{"greeting":"hi"}"#);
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
    let stopped = extensions::calls::handle_within(hello.clone(), Caller::default(), spin, Duration::from_millis(200)).await;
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
    assert_eq!(refused.json()["ErrorCode"], "NotAllowed");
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

// Shares the process-wide registry with the test above.
#[laravel::test(app = extensions_app)]
async fn a_route_sends_mail_to_a_valid_address_only(app: Application) -> laravel::Result<()> {
    create!(User { name: "guest", password: "password" }).await?;
    let _turn = crate::EXTENSIONS.lock().await;
    // The router is process-wide: point it at this test's app only once it holds the turn.
    extensions::route_in_process(app.clone().into_router());
    extensions::load_all().await?;
    let guest = token(&app, "guest").await;
    let mail = laravel::mail::fake();

    app.get("/extensions/hello/api/mail").header("authorization", &guest).await.assert_ok();
    mail.assert_sent_where::<laravel::mail::Message>(|sent| sent.subject() == "Hello" && sent.to()[0].email() == "test@example.com");

    app.get("/extensions/hello/api/mail?to=nobody").header("authorization", &guest).await.assert_status(400);
    mail.assert_sent_times::<laravel::mail::Message>(1);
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

#[laravel::test(app = extensions_app)]
async fn an_instance_serves_the_next_calls_unless_its_call_failed(_app: Application) -> laravel::Result<()> {
    let manifest: extensions::Manifest = serde_json::from_str(MANIFEST)?;
    let wasm = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm");
    // Out of the registry: no event reaches it while it is counted.
    let server = extensions::Server::compile(wasm.into(), &manifest).await.map_err(laravel::Error::msg)?;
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

/// Waits for the instances prepared off the calls.
async fn settle(server: &extensions::Server) {
    for _ in 0..1000 {
        if server.idle() == 2 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
