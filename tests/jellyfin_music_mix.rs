use app::models::{Genre, Item, Library, User, UserPolicy};
use laravel::model::update;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// An album of three tracks: two Electronic (`Opening`, `Pulse`) and one Jazz (`Blue Note`).
async fn seed() -> laravel::Result<(User, Item, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let electronic = create!(Genre { name: "Electronic" }).await?;
    let jazz = create!(Genre { name: "Jazz" }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", name: "Album", sort_name: "Album" }).await?;
    let mut tracks = Vec::new();
    for (name, genre) in [("Opening", &electronic), ("Pulse", &electronic), ("Blue Note", &jazz)] {
        let track = create!(Item { library_id: library.id, parent_id: album.id, kind: "Audio", name: name.to_owned(), sort_name: name.to_owned() }).await?;
        track.genres().attach(genre).await?;
        tracks.push(track);
    }
    // The scanner gives an album the genres of its tracks.
    album.genres().attach([&electronic, &jazz]).await?;
    let first = tracks.remove(0);
    Ok((user, album, first))
}

#[laravel::test]
async fn instant_mix_of_a_track_puts_the_seed_first_and_shares_its_genre(app: Application) -> laravel::Result<()> {
    let (user, _, first) = seed().await?;
    let token = token(&app, &user).await;
    let mix = app.get(format!("/Songs/{}/InstantMix", first.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    mix.assert_ok().assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "Opening").assert_json_path("Items.1.Name", "Pulse");
    Ok(())
}

#[laravel::test]
async fn instant_mix_of_an_album_and_of_a_genre(app: Application) -> laravel::Result<()> {
    let (user, album, _) = seed().await?;
    let token = token(&app, &user).await;
    app.get(format!("/Albums/{}/InstantMix", album.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("TotalRecordCount", 3);
    app.get("/MusicGenres/Jazz/InstantMix").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Blue Note");
    app.get("/MusicGenres/InstantMix").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(400);
    Ok(())
}

#[laravel::test]
async fn lyrics_are_uploaded_by_admins_read_and_deleted(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    // The extension registry is process-wide: hold it, with no lyrics provider, so the 404 below is this test's.
    let _turn = crate::EXTENSIONS.lock().await;
    for provider in app::extensions::with_hook("lyrics") {
        app::extensions::set_enabled(&provider.manifest.id, false).await?;
    }
    let (user, _, first) = seed().await?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin_token = token(&app, &admin).await;
    let token = token(&app, &user).await;
    let path = format!("/Audio/{}/Lyrics", first.id.simple());
    app.post(format!("{path}?fileName=x.lrc")).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).body("[00:12.50]Hello").await.assert_ok();
    app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Lyrics.0.Start", 125_000_000);
    assert!(Item::find(first.id).await?.unwrap().has_lyrics);
    app.post(format!("{path}?fileName=x.lrc")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).body("[00:12.50]Hello").await.assert_status(403);
    app.delete(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_status(204);
    app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(404);
    assert!(!Item::find(first.id).await?.unwrap().has_lyrics);
    app.get(format!("/Audio/{}/RemoteSearch/Lyrics", first.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(403);
    // EnableLyricManagement grants it without being an administrator.
    let mut user = user;
    laravel::model::update!(user { policy: Some(app::models::UserPolicy { enable_lyric_management: true, ..Default::default() }) }).await?;
    app.post(format!("{path}?fileName=x.lrc")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).body("[00:12.50]Hello").await.assert_ok();
    let remote = app.get(format!("/Audio/{}/RemoteSearch/Lyrics", first.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    assert!(remote.json().as_array().is_some_and(|a| a.is_empty()));
    Ok(())
}

#[laravel::test]
async fn instant_mix_keeps_to_the_libraries_the_user_may_open(app: Application) -> laravel::Result<()> {
    let (mut user, album, first) = seed().await?;
    let other = create!(Library { name: "Kids", kind: "music", paths: laravel::db::Json(vec!["/media/kids".into()]) }).await?;
    let hidden = create!(Item { library_id: other.id, kind: "Audio", name: "Hidden", sort_name: "Hidden" }).await?;
    hidden.genres().attach(&Genre::first_where(Genre::name.eq("Electronic")).await?.unwrap()).await?;
    let music = album.library_id.unwrap().simple().to_string();
    update!(user { policy: Some(UserPolicy { enable_all_folders: false, enabled_folders: vec![music], ..Default::default() }) }).await?;
    let bearer = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/Songs/{}/InstantMix", first.id.simple())).header("authorization", bearer.as_str()).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    app.get(format!("/Songs/{}/InstantMix", hidden.id.simple())).header("authorization", bearer.as_str()).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn instant_mix_totals_all_matches_before_the_limit(app: Application) -> laravel::Result<()> {
    let (user, _, _) = seed().await?;
    let token = token(&app, &user).await;
    let body = app.get("/MusicGenres/Electronic/InstantMix?limit=1").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert_eq!((body["TotalRecordCount"].as_u64(), body["Items"].as_array().unwrap().len()), (Some(2), 1));
    Ok(())
}

#[laravel::test]
async fn lyrics_need_a_file_name_with_an_extension_a_body_and_a_track(app: Application) -> laravel::Result<()> {
    let (_, _, first) = seed().await?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let path = format!("/Audio/{}/Lyrics", first.id.simple());
    app.post(&path).header("authorization", &t).body("[00:12.50]Hello").await.assert_status(400);
    app.post(format!("{path}?fileName=x")).header("authorization", &t).body("[00:12.50]Hello").await.assert_status(400);
    app.post(format!("{path}?fileName=x.lrc")).header("authorization", &t).body("").await.assert_status(400);
    let movie = create!(Item { kind: "Movie", name: "Heat", sort_name: "heat" }).await?;
    app.post(format!("/Audio/{}/Lyrics?fileName=x.lrc", movie.id.simple())).header("authorization", &t).body("[00:12.50]Hello").await.assert_status(404);
    Ok(())
}
