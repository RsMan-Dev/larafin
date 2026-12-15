use app::models::{Item, Library, User, Stored};
use base64::Engine;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

async fn movie(media: serde_json::Value) -> laravel::Result<Item> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 250 }).await?;
    film.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(film)
}

#[laravel::test]
async fn uploaded_subtitles_are_listed_served_and_removed(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let film = movie(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }] })).await?;
    let (id, token, other) = (film.id.simple().to_string(), token(&app, &admin).await, token(&app, &viewer).await);
    let columns = |item: Item| (item.container, item.has_subtitles, item.part_count);
    assert_eq!(columns(film.clone()), (Some(String::from("mkv")), false, Some(1)));
    let srt = "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n";
    let body = json!({ "Language": "fre", "Format": "srt", "IsForced": false, "Data": base64::engine::general_purpose::STANDARD.encode(srt) });
    app.post(format!("/Videos/{id}/Subtitles")).header("authorization", format!("MediaBrowser Token=\"{}\"", other)).json(body.clone()).await.assert_forbidden();
    app.post(format!("/Videos/{id}/Subtitles")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(body).await.assert_no_content();
    app.post(format!("/items/{id}/playback_info")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("MediaSources.0.MediaStreams.1.IsExternal", true)
        .assert_json_path("MediaSources.0.MediaStreams.1.Language", "fra");
    assert_eq!(columns(Item::find(film.id).await?.unwrap()), (Some(String::from("mkv")), true, Some(1)));
    let list = app.get(format!("/Videos/{id}/{id}/Subtitles/1/subtitles.m3u8?ApiKey={token}")).await.assert_ok().text();
    assert!(list.contains(&format!("#EXTINF:250,\n0/stream.vtt?ApiKey={token}")));
    app.delete(format!("/Videos/{id}/Subtitles/0")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.delete(format!("/Videos/{id}/Subtitles/1")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert_eq!(Item::query().with(Item::media).find(film.id).await?.unwrap().media_data().unwrap().streams.len(), 1);
    assert!(!Item::find(film.id).await?.unwrap().has_subtitles);
    Ok(())
}

#[laravel::test]
async fn trickplay_attachments_and_hls_routes(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let user = User::factory().create().await?;
    let media = json!({ "container": "mkv", "trickplay": { "width": 320, "height": 180, "count": 25, "tiles": 1, "bandwidth": 800 },
        "streams": [{ "index": 0, "type": "Video" }, { "index": 1, "type": "EmbeddedImage", "codec": "ttf", "file_name": "a.ttf", "mime_type": "font/ttf" }] });
    let film = movie(media).await?;
    let (id, token) = (film.id.simple().to_string(), token(&app, &user).await);
    app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path(&format!("Trickplay.{id}.320.ThumbnailCount"), 25)
        .assert_json_path(&format!("Trickplay.{id}.320.TileWidth"), 10);
    let tiles = app.get(format!("/Videos/{id}/Trickplay/320/tiles.m3u8?ApiKey={token}")).await.assert_ok().text();
    assert!(tiles.contains("#EXT-X-TILES:RESOLUTION=320x180,LAYOUT=10x10,DURATION=10"), "{tiles}");
    assert!(tiles.contains(&format!("0.jpg?MediaSourceId={id}&ApiKey={token}")));
    let by_header = app.get(format!("/Videos/{id}/Trickplay/320/tiles.m3u8")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().text();
    assert!(by_header.contains(&format!("0.jpg?MediaSourceId={id}&ApiKey={token}")), "{by_header}");
    app.get(format!("/Videos/{id}/Trickplay/640/tiles.m3u8?ApiKey={token}")).await.assert_not_found();
    // MediaSourceId names a version of the item, not any item: another film does not lend its trickplay.
    let plain = movie(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }] })).await?;
    app.get(format!("/Videos/{}/Trickplay/320/tiles.m3u8?MediaSourceId={id}&ApiKey={token}", plain.id.simple())).await.assert_not_found();
    laravel::storage::disk("local")?.put(&format!("trickplay/{id}/320/0.jpg"), b"jpeg".to_vec()).await?;
    app.get(format!("/Videos/{id}/Trickplay/320/0.jpg?ApiKey={token}")).await.assert_ok().assert_header("content-type", "image/jpeg").assert_see("jpeg");
    app.get(format!("/Videos/{id}/Trickplay/320/1.jpg?ApiKey={token}")).await.assert_not_found();
    app.post(format!("/items/{id}/playback_info")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("MediaSources.0.MediaAttachments.0.FileName", "a.ttf")
        .assert_json_path_where::<Vec<serde_json::Value>>("MediaSources.0.MediaStreams", |s| s.len() == 1);
    app.get(format!("/Videos/{id}/live.m3u8?ApiKey={token}")).await.assert_ok();
    let legacy = app.get(format!("/Videos/{id}/hls/x/stream.m3u8?ApiKey={token}")).await.assert_ok().text();
    assert!(legacy.contains(&format!("\n0.ts?ApiKey={token}")));
    app.delete("/Videos/ActiveEncodings?DeviceId=d&PlaySessionId=s").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get("/FallbackFont/Fonts").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn only_an_admin_or_an_allowed_user_manages_subtitles(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let film = movie(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }] })).await?;
    let (id, admin_token, viewer_token) = (film.id.simple().to_string(), token(&app, &admin).await, token(&app, &viewer).await);
    let body = json!({ "Language": "fre", "Format": "srt", "IsForced": false, "Data": base64::engine::general_purpose::STANDARD.encode("1\n") });
    app.post(format!("/Videos/{id}/Subtitles")).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).json(body.clone()).await.assert_forbidden();
    app.post(format!("/Videos/{id}/Subtitles")).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).json(body).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn only_administrators_see_file_paths(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["films".into()]) }).await?;
    let mut film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", path: "films/Heat.mkv" }).await?;
    film.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }] })).unwrap()).await?;
    let id = film.id.simple().to_string();
    for (user, shown) in [(&admin, true), (&viewer, false)] {
        let auth = format!("MediaBrowser Token=\"{}\"", token(&app, user).await);
        let list = app.get(format!("/Items?Ids={id}&Fields=Path,MediaSources")).header("authorization", auth.clone()).await.assert_ok().json();
        let info = app.post(format!("/items/{id}/playback_info")).header("authorization", auth).await.assert_ok().json();
        for path in [&list["Items"][0]["Path"], &list["Items"][0]["MediaSources"][0]["Path"], &info["MediaSources"][0]["Path"]] {
            assert_eq!(path.as_str().is_some_and(|p| p.ends_with("films/Heat.mkv")), shown, "{path}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_subtitle_manager_uploads_but_only_an_admin_removes_a_track(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let manager = create!(User { name: "manager", password: "password", policy: Some(app::models::UserPolicy { enable_subtitle_management: true, ..Default::default() }) }).await?;
    let film = movie(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video" }] })).await?;
    let (id, token, manager_token) = (film.id.simple().to_string(), token(&app, &admin).await, token(&app, &manager).await);
    let body = json!({ "Language": "fre", "Format": "srt", "IsForced": false, "Data": base64::engine::general_purpose::STANDARD.encode("1\n00:00:01,000 --> 00:00:02,000\nBonjour\n") });
    app.post(format!("/Videos/{id}/Subtitles")).header("authorization", format!("MediaBrowser Token=\"{manager_token}\"")).json(body).await.assert_no_content();
    app.delete(format!("/Videos/{id}/Subtitles/1")).header("authorization", format!("MediaBrowser Token=\"{manager_token}\"")).await.assert_forbidden();
    app.delete(format!("/Videos/{id}/Subtitles/1")).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_no_content();
    assert_eq!(Item::query().with(Item::media).find(film.id).await?.unwrap().media_data().unwrap().streams.len(), 1);
    Ok(())
}
