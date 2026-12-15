use app::models::{Genre, Item, Library, User, LazyJson};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// An artist with one album of two tracks, all in the "Electronic" genre.
async fn seed() -> laravel::Result<(User, Item, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["/media/music".into()]) }).await?;
    let electronic = create!(Genre { name: "Electronic" }).await?;
    let artist = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Daft Punk", sort_name: "daft punk" }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: artist.id, name: "Discovery", sort_name: "discovery", artists: Some(LazyJson::from(vec!["Daft Punk".into()])), album_artist_list: Some(LazyJson::from(vec!["Daft Punk".into()])) }).await?;
    for (number, title) in [(1, "One More Time"), (2, "Aerodynamic")] {
        let track = create!(Item { library_id: library.id, kind: "Audio", parent_id: album.id, name: title, sort_name: title, index_number: number, parent_index_number: 1, artists: Some(LazyJson::from(vec!["Daft Punk".into()])) }).await?;
        track.genres().attach(&electronic).await?;
    }
    Ok((user, artist, album))
}

#[laravel::test]
async fn artists_and_album_artists_list_the_artist(app: Application) -> laravel::Result<()> {
    let (user, ..) = seed().await?;
    let token = token(&app, &user).await;
    app.get("/Artists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Daft Punk");
    app.get("/Artists/AlbumArtists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get("/Artists/Daft%20Punk").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Type", "MusicArtist").assert_json_path("SongCount", 2).assert_json_path("AlbumCount", 1).assert_json_path("ChildCount", 3);
    // Jellyfin makes an artist for any name asked.
    app.get("/Artists/Nobody").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Type", "MusicArtist").assert_json_path("SongCount", 0);
    app.get("/MusicGenres").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Electronic").assert_json_path("Items.0.Type", "MusicGenre");
    Ok(())
}

#[laravel::test]
async fn tracks_carry_their_album_and_artists(app: Application) -> laravel::Result<()> {
    let (user, artist, album) = seed().await?;
    let token = token(&app, &user).await;
    app.get(format!("/Items?IncludeItemTypes=Audio&AlbumIds={}&Recursive=true", album.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Album", "Discovery")
        .assert_json_path("Items.0.AlbumId", album.id.simple().to_string()).assert_json_path("Items.0.Artists.0", "Daft Punk")
        .assert_json_path("Items.0.ArtistItems.0.Id", artist.id.simple().to_string()).assert_json_path("Items.0.MediaType", "Audio");
    app.get(format!("/Items?ArtistIds={}&IncludeItemTypes=MusicAlbum&Recursive=true", artist.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Discovery");
    app.get("/Items/Counts").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SongCount", 2).assert_json_path("AlbumCount", 1).assert_json_path("ArtistCount", 1);
    Ok(())
}

#[laravel::test]
async fn a_compilation_artist_counts_the_tracks_of_its_albums(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["/media/music".into()]) }).await?;
    let various = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Various Artists", sort_name: "various artists" }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: various.id, name: "Hits", sort_name: "hits", artists: Some(LazyJson::from(vec!["Singer".into()])), album_artist_list: Some(LazyJson::from(vec!["Various Artists".into()])) }).await?;
    create!(Item { library_id: library.id, kind: "Audio", parent_id: album.id, name: "Song", sort_name: "song", artists: Some(LazyJson::from(vec!["Singer".into()])) }).await?;
    let token = token(&app, &user).await;
    // Jellyfin gives a track its album's artists, so the compilation artist counts it.
    app.get("/Artists/Various%20Artists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SongCount", 1).assert_json_path("AlbumCount", 1).assert_json_path("ChildCount", 2);
    Ok(())
}

#[laravel::test]
async fn artists_carry_the_run_time_of_their_tracks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["/media/music".into()]) }).await?;
    let artist = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Timed", sort_name: "timed" }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: artist.id, name: "Clock", sort_name: "clock", artists: Some(LazyJson::from(vec!["Timed".into()])) }).await?;
    for (title, ticks) in [("Tick", 50_000_000), ("Tock", 100_000_000)] {
        create!(Item { library_id: library.id, kind: "Audio", parent_id: album.id, name: title, sort_name: title, duration_ticks: Some(ticks), artists: Some(LazyJson::from(vec!["Timed".into()])) }).await?;
    }
    let token = token(&app, &user).await;
    // Jellyfin sums the tracks' run times in the list, and writes zeros in the detail.
    app.get("/Artists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Timed").assert_json_path("Items.0.RunTimeTicks", 150000000);
    app.get("/Artists/Timed").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("RunTimeTicks", 0).assert_json_path("CumulativeRunTimeTicks", 0);
    Ok(())
}
