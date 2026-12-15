use app::models::{Item, Library, User, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn media_app() -> Application {
    let root = std::env::temp_dir().join(format!("versions-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("movies/Alien")).unwrap();
    std::fs::write(root.join("movies/Alien/alien - 720p.mkv"), b"small").unwrap();
    std::fs::write(root.join("movies/Alien/alien - 2160p.mkv"), b"large").unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = media_app)]
async fn merged_files_play_as_versions_of_one_movie(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let video = |w: i64| serde_json::from_value::<Stored>(json!({ "container": "mkv", "streams": [{ "index": 0, "type": "Video", "codec": "h264", "width": w, "height": w / 2 }],
        "trickplay": { "width": 320, "height": 160, "count": 9, "tiles": 1, "bandwidth": 800 } })).unwrap();
    let mut small = create!(Item { library_id: library.id, kind: "Movie", name: "Alien 720p", sort_name: "Alien", path: "movies/Alien/alien - 720p.mkv" }).await?;
    small.save_media(video(1280)).await?;
    let mut large = create!(Item { library_id: library.id, kind: "Movie", name: "Alien 2160p", sort_name: "Alien", path: "movies/Alien/alien - 2160p.mkv" }).await?;
    large.save_media(video(3840)).await?;
    assert_eq!((small.width, small.height, large.width, large.height), (Some(1280), Some(640), Some(3840), Some(1920)));
    let (s, l) = (small.id.simple().to_string(), large.id.simple().to_string());

    app.post(format!("/Videos/MergeVersions?ids={s},{l}")).header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_forbidden();
    app.post(format!("/Videos/MergeVersions?ids={s}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.post(format!("/Videos/MergeVersions?ids={s},{s}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.post(format!("/Videos/MergeVersions?ids={s},{l}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let show = create!(Item { library_id: library.id, kind: "Series", name: "Show", sort_name: "Show" }).await?;
    app.delete(format!("/Videos/{}/AlternateSources", show.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_status(404);
    app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Id", l.as_str());
    let listed = app.get("/Items?Recursive=true&IncludeItemTypes=Movie&Fields=MediaSourceCount").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(listed["Items"][0]["MediaSourceCount"], 2);
    let bare = app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(bare["Items"][0].get("MediaSourceCount").is_none());
    let shown = app.get(format!("/Items/{l}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["MediaSourceCount"], 2);
    assert_eq!(shown["MediaSources"][1]["Id"], s.as_str());
    // The version asked for comes first, as Jellyfin's preferred source, whatever its width.
    let asked = app.get(format!("/Items/{s}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(asked["MediaSources"][0]["Id"], s.as_str());
    app.post(format!("/items/{s}/playback_info")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("MediaSources.0.Id", s.as_str());
    let mut keyed: Vec<_> = shown["Trickplay"].as_object().unwrap().keys().cloned().collect();
    keyed.sort();
    assert_eq!(keyed, { let mut both = vec![s.clone(), l.clone()]; both.sort(); both });
    let local = laravel::storage::disk("local")?;
    local.put(&format!("trickplay/{s}/320/0.jpg"), b"small tile".to_vec()).await?;
    local.put(&format!("trickplay/{l}/320/0.jpg"), b"large tile".to_vec()).await?;
    assert_eq!(app.get(format!("/Videos/{l}/Trickplay/320/0.jpg?MediaSourceId={s}&ApiKey={t}")).await.assert_ok().text(), "small tile");
    assert_eq!(app.get(format!("/Videos/{l}/Trickplay/320/0.jpg?ApiKey={t}")).await.assert_ok().text(), "large tile");
    let info = app.post(format!("/Items/{l}/PlaybackInfo")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "MediaSourceId": s })).await.assert_ok().json();
    assert_eq!(info["MediaSources"].as_array().unwrap().len(), 1);
    assert_eq!(app.get(format!("/Videos/{l}/stream?Static=true&MediaSourceId={s}&ApiKey={t}")).await.assert_ok().text(), "small");
    app.request(http::Method::HEAD, format!("/Videos/{s}/stream?Static=true&ApiKey={t}")).await.assert_ok();
    let file = app.get(format!("/Items/{s}/Download?ApiKey={v}")).await.assert_ok()
        .assert_header("content-disposition", "attachment; filename=\"alien - 720p.mkv\"; filename*=UTF-8''alien%20-%20720p.mkv").text();
    assert_eq!(file, "small");
    let logged = app::models::Activity::query().filter(app::models::Activity::kind.eq("UserDownloadingContent")).get().await?;
    assert_eq!(logged.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), [format!("{} is downloading Alien 720p", viewer.name)]);
    app.get(format!("/Items/{}/Download?ApiKey={v}", library.id.simple())).await.assert_not_found();
    app.post(format!("/Users/{}/Policy", viewer.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t))
        .json(json!({ "EnableAllFolders": false, "EnabledFolders": [] })).await.assert_no_content();
    app.get(format!("/Items/{s}/Download?ApiKey={v}")).await.assert_not_found();
    app.get(format!("/Items/{s}/File?ApiKey={v}")).await.assert_not_found();
    app.get(format!("/Items/{s}/Images?ApiKey={v}")).await.assert_not_found();
    app.get(format!("/Videos/{s}/AdditionalParts?ApiKey={v}")).await.assert_not_found();
    app.post(format!("/Users/{}/Policy", viewer.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t))
        .json(json!({ "EnableContentDownloading": false })).await.assert_no_content();
    app.get(format!("/Items/{s}/Download?ApiKey={v}")).await.assert_forbidden();
    app.get(format!("/Items/{s}/CriticReviews")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_status(404);
    app.get("/Channels/Features").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();
    app.get(format!("/Items/{s}/RemoteSearch/Subtitles/fre")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();
    app.post(format!("/Items/{s}/ContentType?contentType=movies")).header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_forbidden();
    app.post(format!("/Items/{s}/ContentType?contentType=movies")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post(format!("/Items/{s}/Refresh")).header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_forbidden();
    app.post(format!("/Items/{s}/Refresh?ReplaceAllMetadata=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    assert_eq!(Item::query().with(Item::media).find(small.id).await?.unwrap().media_data().unwrap().streams[0].width, Some(1280));
    app.get(format!("/Videos/{s}/AdditionalParts")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);

    app.delete(format!("/Videos/{s}/AlternateSources")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    app.delete("/Videos/0123456789abcdef0123456789abcdef/AlternateSources").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();
    std::fs::remove_dir_all(std::env::temp_dir().join(format!("versions-media-{}", std::process::id())))?;
    Ok(())
}
