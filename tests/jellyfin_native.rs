use app::models::{Item, Library, Stored, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const AUTH: &str = r#"MediaBrowser Client="Tv", Device="Salon", DeviceId="tv1", Version="1""#;

async fn login(app: &Application, user: &User) -> Value {
    app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": "password" })).await.assert_ok().json()
}

async fn token(app: &Application, user: &User) -> String {
    login(app, user).await["AccessToken"].as_str().unwrap().to_owned()
}

async fn film(library: &Library, name: &str, streams: Value) -> laravel::Result<Item> {
    let media = json!({ "container": "mkv", "streams": streams });
    Ok(create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100, media: Some(serde_json::from_value::<Stored>(media).unwrap()) }).await?)
}

async fn films() -> laravel::Result<Library> {
    Ok(create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?)
}

#[laravel::test]
async fn sign_ins_send_the_session_supported_commands(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let signed = login(&app, &user).await;
    assert_eq!(signed["SessionInfo"]["SupportedCommands"], json!([]));

    let token = signed["AccessToken"].as_str().unwrap().to_owned();
    let started = app.post("/QuickConnect/Initiate").header("authorization", AUTH).await.assert_ok().json();
    let (secret, code) = (started["Secret"].as_str().unwrap().to_owned(), started["Code"].as_str().unwrap().to_owned());
    app.post(format!("/QuickConnect/Authorize?code={code}")).header("x-emby-token", &token).await.assert_ok();
    let quick = app.post("/Users/AuthenticateWithQuickConnect").header("authorization", AUTH).json(json!({ "Secret": secret })).await.assert_ok().json();
    assert_eq!(quick["SessionInfo"]["SupportedCommands"], json!([]));
    Ok(())
}

#[laravel::test]
async fn every_stream_sends_the_kotlin_required_flags(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = films().await?;
    // An uploaded subtitle is stored without probe flags.
    let heat = film(&library, "Heat", json!([{ "index": 0, "type": "Video" }, { "index": 1, "type": "Subtitle", "codec": "srt", "is_external": true, "uploaded": true }])).await?;
    let token = token(&app, &user).await;

    let item = app.get(format!("/Items/{}", heat.id.simple())).header("x-emby-token", &token).await.assert_ok().json();
    for stream in item["MediaStreams"].as_array().unwrap() {
        for key in ["IsInterlaced", "IsDefault", "IsForced", "IsHearingImpaired", "Type", "Index", "IsExternal", "IsTextSubtitleStream", "SupportsExternalStream"] {
            assert!(stream.get(key).is_some(), "{} stream lacks {key}", stream["Type"]);
        }
    }
    assert_eq!(item["MediaStreams"][1]["IsInterlaced"], false);
    Ok(())
}
