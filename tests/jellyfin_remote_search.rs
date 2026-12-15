use app::models::{Item, User, LazyJson};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn tmdb_app() -> Application {
    app::testing::configure().with_envs([("TMDB_API_KEY", "k"), ("TMDB_URL", "https://tmdb.test/3")]).create()
}

#[laravel::test(app = tmdb_app)]
async fn a_movie_search_merges_tmdb_and_omdb_matches(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/search/movie*", json!({ "results": [{ "id": 348, "title": "Alien", "release_date": "1979-05-25", "poster_path": "/p.jpg" }] }))
        .with("www.omdbapi.com*", json!({ "Response": "True", "Search": [{ "Title": "Alien", "Year": "1979", "imdbID": "tt0078748", "Poster": "https://m.media-amazon.com/p.jpg" }] }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let query = json!({ "SearchInfo": { "Name": "Alien", "Year": 1979 } });

    let found = app.post("/Items/RemoteSearch/Movie").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(query).await.assert_ok().json();
    assert_eq!(found.as_array().unwrap().len(), 2, "{found}");
    assert_eq!(found[0]["SearchProviderName"], "TheMovieDb", "{found}");
    assert_eq!(found[0]["ProviderIds"]["Tmdb"], "348", "{found}");
    assert_eq!(found[0]["PremiereDate"], "1979-05-25T00:00:00.0000000Z", "{found}");
    assert_eq!(found[0]["Artists"], json!([]));
    assert_eq!(found[1]["SearchProviderName"], "The Open Movie Database", "{found}");
    assert_eq!(found[1]["ProviderIds"]["Imdb"], "tt0078748", "{found}");
    assert_eq!(found[1]["ImageUrl"], "https://m.media-amazon.com/p.jpg", "{found}");
    http.assert_sent(|r| r.url().contains("apikey=2c9d9507") && r.url().contains("s=Alien"));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn a_named_provider_alone_is_asked(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("www.omdbapi.com*", json!({ "Response": "False" }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let query = json!({ "SearchInfo": { "Name": "Alien" }, "SearchProviderName": "The Open Movie Database" });

    let found = app.post("/Items/RemoteSearch/Movie").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(query).await.assert_ok().json();
    assert_eq!(found, json!([]));
    http.assert_not_sent(|r| r.url().contains("tmdb.test"));
    Ok(())
}

#[laravel::test]
async fn a_music_artist_merges_musicbrainz_and_theaudiodb(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("musicbrainz.org/ws/2/artist/*", json!({ "artists": [{ "id": "mb-1", "name": "Band", "life-span": { "begin": "1990" } }] }))
        .with("www.theaudiodb.com/api/v1/json/195003/search.php*", json!({ "artists": [{ "idArtist": "111", "strArtist": "Band", "strMusicBrainzID": "MB-1", "strArtistThumb": "https://r2.theaudiodb.com/a.jpg" }] }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;

    let found = app.post("/Items/RemoteSearch/MusicArtist").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "SearchInfo": { "Name": "Band" } })).await.assert_ok().json();
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["ProviderIds"], json!({ "MusicBrainzArtist": "mb-1", "AudioDbArtist": "111" }), "{found}");
    assert_eq!(found[0]["ImageUrl"], "https://r2.theaudiodb.com/a.jpg", "{found}");
    assert_eq!(found[0]["SearchProviderName"], "MusicBrainz", "{found}");
    assert_eq!(found[0]["ProductionYear"], 1990);
    http.assert_sent(|r| r.url().contains("search.php?s=Band"));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn kinds_are_checked_by_role_and_name(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    app.post("/Items/RemoteSearch/Person").header("authorization", format!("MediaBrowser Token=\"{v}\"")).json(json!({})).await.assert_forbidden();
    let book = app.post("/Items/RemoteSearch/Book").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({})).await.assert_ok().json();
    assert_eq!(book, json!([]));
    app.post("/Items/RemoteSearch/Foo").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({})).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn applying_a_music_match_replaces_the_item_ids(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = client::fake()
        .with("www.theaudiodb.com/api/v1/json/195003/artist-mb.php*", json!({ "artists": null }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let ids = std::collections::BTreeMap::from([("AudioDbArtist".to_owned(), "old".to_owned())]);
    let artist = create!(Item { kind: "MusicArtist", name: "Band", sort_name: "band", library_id: Some(music().await?), provider_ids: Some(LazyJson::from(ids)) }).await?;
    let id = artist.id.simple().to_string();

    app.post(format!("/Items/RemoteSearch/Apply/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "ProviderIds": { "MusicBrainzArtist": "mb-1" } })).await.assert_no_content();
    http.assert_sent(|r| r.url().ends_with("artist-mb.php?i=mb-1"));
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["ProviderIds"], json!({ "MusicBrainzArtist": "mb-1" }), "{shown}");
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn applying_an_imdb_match_to_a_movie_looks_it_up_in_tmdb(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/find/tt0078748*", json!({ "movie_results": [{ "id": 348 }] }))
        .with("tmdb.test/3/movie/348?*", json!({ "title": "Alien", "release_date": "1979-05-25" }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", library_id: None, provider_ids: None }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/RemoteSearch/Apply/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "ProviderIds": { "Imdb": "tt0078748" } })).await.assert_no_content();
    http.assert_sent(|r| r.url().contains("find/tt0078748"));
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(shown["Name"], "Alien", "{shown}");
    Ok(())
}

/// A music library as the dashboard creates it: Jellyfin's server defaults keep TheAudioDB off for a type no library configured.
async fn music() -> laravel::Result<laravel::str::Uuid> {
    let fetchers = json!(["TheAudioDB", "MusicBrainz"]);
    let options = json!({ "TypeOptions": [{ "Type": "MusicArtist", "MetadataFetchers": fetchers }, { "Type": "MusicAlbum", "MetadataFetchers": fetchers }] });
    Ok(create!(app::models::Library { name: "Music", kind: "music", paths: laravel::db::Json(Vec::<String>::new()), options: Some(options) }).await?.id)
}
