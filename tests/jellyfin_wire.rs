use app::models::{Item, Library, User, UserItem, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Keys of these maps are data (provider names, image kinds, hashes), so they are not checked.
const DATA_KEYS: [&str; 3] = ["ProviderIds", "ImageTags", "ImageBlurHashes"];

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// Every key is PascalCase without `_`, at any depth.
fn assert_pascal(value: &Value, path: &str) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                assert!(!key.contains('_') && key.starts_with(char::is_uppercase), "{path}.{key} is not PascalCase");
                if !DATA_KEYS.contains(&key.as_str()) {
                    assert_pascal(inner, &format!("{path}.{key}"));
                }
            }
        }
        Value::Array(items) => {
            for (i, inner) in items.iter().enumerate() {
                assert_pascal(inner, &format!("{path}.{i}"));
            }
        }
        _ => {}
    }
}

/// The streams and chapters as scan stores them.
fn media() -> Value {
    json!({ "container": "mkv",
        "streams": [
            { "index": 0, "type": "Video", "codec": "hevc", "width": 1920, "height": 1080, "average_frame_rate": 23.976 },
            { "index": 1, "type": "Audio", "codec": "eac3", "language": "fre", "channels": 6, "channel_layout": "5.1", "is_default": true }
        ],
        "chapters": [{ "name": "Intro", "start_seconds": 0.0 }] })
}

#[laravel::test]
async fn responses_are_pascal_case_on_the_wire(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 7020 }).await?;
    film.save_media(serde_json::from_value::<Stored>(media()).unwrap()).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let mut episodes = Vec::new();
    for number in 1..=2 {
        episodes.push(create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: format!("Episode {number}"),
            sort_name: format!("Episode {number}"), index_number: number, parent_index_number: 1, runtime_seconds: 3000 }).await?);
    }
    // An episode without a season, filed directly under its series, counts once.
    create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Episode", name: "Special", sort_name: "Special", runtime_seconds: 3000 }).await?;
    create!(UserItem { user_id: user.id, item_id: episodes[0].id, played: true }).await?;

    let (uid, fid, sid) = (user.id.simple(), film.id.simple(), series.id.simple());
    let listing = app.get(format!("/Users/{uid}/Items?Recursive=true&Fields=RecursiveItemCount,IsHD")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_pascal(&listing, "listing");
    let items = listing["Items"].as_array().unwrap();
    let show = items.iter().find(|i| i["Name"] == "Severance").unwrap();
    assert_eq!(show["RecursiveItemCount"], 3);
    assert_eq!(show["UserData"]["UnplayedItemCount"], 2);
    assert!((show["UserData"]["PlayedPercentage"].as_f64().unwrap() - 100.0 / 3.0).abs() < 0.01);
    assert!(show.get("IsHD").is_none(), "a series has no IsHD: Jellyfin omits nulls");
    let movie = items.iter().find(|i| i["Name"] == "Heat").unwrap();
    assert_eq!(movie["IsHD"], true);

    let one = app.get(format!("/Items/{fid}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_pascal(&one, "item");

    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let episodes = app.get(format!("/Shows/{sid}/Episodes")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_pascal(&episodes, "episodes");
    assert_eq!(episodes["Items"].as_array().unwrap().len(), 3);

    let info = app.post(format!("/Items/{fid}/PlaybackInfo")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_pascal(&info, "playback");
    Ok(())
}
