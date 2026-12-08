use std::collections::BTreeMap;

use app::models::{Item, User};
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 4).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[laravel::test]
async fn a_new_music_library_offers_the_music_providers_turned_on(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let options = app.get("/Libraries/AvailableOptions?LibraryContentType=music&IsNewLibrary=true").header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    let types: Vec<_> = options["TypeOptions"].as_array().unwrap().iter().map(|t| t["Type"].clone()).collect();
    assert_eq!(types, vec![json!("MusicArtist"), json!("MusicAlbum"), json!("Audio"), json!("MusicVideo")]);
    assert_eq!(options["TypeOptions"][0]["MetadataFetchers"], json!([{ "Name": "TheAudioDB", "DefaultEnabled": true }, { "Name": "MusicBrainz", "DefaultEnabled": true }]));
    assert_eq!(options["TypeOptions"][1]["ImageFetchers"], json!([{ "Name": "TheAudioDB", "DefaultEnabled": true }]));
    assert_eq!(options["MetadataSavers"], json!([{ "Name": "Nfo", "DefaultEnabled": false }]));
    let movies = app.get("/Libraries/AvailableOptions?LibraryContentType=movies&IsNewLibrary=true").header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(movies["TypeOptions"][0]["MetadataFetchers"][1], json!({ "Name": "The Open Movie Database", "DefaultEnabled": false }));
    assert_eq!(movies["TypeOptions"][0]["SimilarItemProviders"], json!([{ "Name": "TheMovieDb", "DefaultEnabled": false }, { "Name": "Local Genre/Tag", "DefaultEnabled": true }]));
    Ok(())
}

#[laravel::test]
async fn a_track_carries_its_own_and_its_album_gain(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let album = create!(Item { kind: "MusicAlbum", name: "Album", sort_name: "album", normalization_gain: Some(-7.5) }).await?;
    let track = create!(Item { kind: "Audio", name: "Track", sort_name: "track", parent_id: Some(album.id), normalization_gain: Some(-3.25) }).await?;
    let shown = app.get(format!("/Items/{}", track.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["NormalizationGain"], -3.25);
    assert_eq!(shown["AlbumNormalizationGain"], -7.5);
    let shown = app.get(format!("/Items/{}", album.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["NormalizationGain"], -7.5);
    Ok(())
}

#[laravel::test]
async fn a_full_refresh_fills_an_artist_from_musicbrainz_and_theaudiodb(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = client::fake()
        .with("musicbrainz.org/ws/2/artist/*", json!({ "artists": [{ "id": "mb-1", "name": "Band" }] }))
        .with("www.theaudiodb.com/api/v1/json/195003/artist-mb.php*", json!({ "artists": [{ "idArtist": "111", "strBiographyEN": "<b>A band.</b>", "strBiographyFR": "Un groupe.", "intFormedYear": "1990",
            "strGenre": "Rock", "strArtistThumb": "https://r2.theaudiodb.com/thumb.jpg", "strArtistLogo": null, "intMembers": 4 }] }))
        .with("r2.theaudiodb.com/*", client::response().body(png()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let artist = create!(Item { kind: "MusicArtist", name: "Band", sort_name: "band", library_id: Some(music().await?) }).await?;
    let id = artist.id.simple().to_string();

    app.post(format!("/Items/{id}/Refresh")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    http.assert_nothing_sent();
    app.post(format!("/Items/{id}/Refresh?MetadataRefreshMode=FullRefresh")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    http.assert_sent(|r| r.url().contains("musicbrainz.org/ws/2/artist/") && r.headers().get("user-agent").is_some_and(|a| a.to_str().unwrap_or_default().starts_with("Larafin/")));
    http.assert_sent(|r| r.url().ends_with("artist-mb.php?i=mb-1"));
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["Overview"], "A band.", "{shown}");
    assert_eq!(shown["ProductionYear"], 1990);
    assert_eq!(shown["ProviderIds"], json!({ "MusicBrainzArtist": "mb-1", "AudioDbArtist": "111" }));
    assert_eq!(shown["Genres"], json!(["Rock"]));
    assert!(shown["ImageTags"]["Primary"].is_string(), "{shown}");
    assert!(shown["ImageTags"].get("Logo").is_none());
    Ok(())
}

#[laravel::test]
async fn an_album_is_found_by_its_release_group_and_keeps_what_it_has(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("www.theaudiodb.com/api/v1/json/195003/album-mb.php*", json!({ "album": [{ "idAlbum": "222", "idArtist": "111", "strDescriptionEN": "From the web.", "intYearReleased": "2001", "strMusicBrainzArtistID": "mb-1" }] }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let ids = BTreeMap::from([("MusicBrainzReleaseGroup".to_owned(), "rg-1".to_owned())]);
    let album = create!(Item { kind: "MusicAlbum", name: "Album", sort_name: "album", library_id: Some(music().await?), overview: Some("Mine.".to_owned()), provider_ids: Some(db::Json(ids)) }).await?;
    let id = album.id.simple().to_string();

    app.post(format!("/Items/{id}/Refresh?MetadataRefreshMode=FullRefresh")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    http.assert_sent(|r| r.url().ends_with("album-mb.php?i=rg-1"));
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["Overview"], "Mine.");
    assert_eq!(shown["ProductionYear"], 2001);
    assert_eq!(shown["ProviderIds"]["AudioDbAlbum"], "222");
    assert_eq!(shown["ProviderIds"]["MusicBrainzAlbumArtist"], "mb-1");

    app.post(format!("/Items/{id}/Refresh?ReplaceAllMetadata=true")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["Overview"], "From the web.");
    Ok(())
}

/// A music library as the dashboard creates it: Jellyfin's server defaults keep TheAudioDB off for a type no library configured.
async fn music() -> laravel::Result<laravel::str::Uuid> {
    let fetchers = json!(["TheAudioDB", "MusicBrainz"]);
    let options = json!({ "TypeOptions": [{ "Type": "MusicArtist", "MetadataFetchers": fetchers }, { "Type": "MusicAlbum", "MetadataFetchers": fetchers }] });
    Ok(create!(app::models::Library { name: "Music", kind: "music", paths: laravel::db::Json(Vec::<String>::new()), options: Some(options) }).await?.id)
}
