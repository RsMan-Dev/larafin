//! Jellyfin's item search through Meilisearch returns the items SQL returns, filter by filter. Set
//! `SEARCH_ENGINE_LIVE=1` with `MEILISEARCH_HOST` to run it.

use std::collections::BTreeSet;
use std::time::Duration;

use app::models::{Genre, Item, ItemGenre, ItemPerson, Library, LazyJson, Person, PlaylistUser, User};
use laravel::model::{create, joined};
use laravel::search::{Searchable, __Declared};
use laravel::str::Uuid;
use laravel::testing::prelude::*;

fn uid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub(crate) fn app_with(engine: &str, mut envs: Vec<(&'static str, String)>) -> Application {
    let file = database_file(engine);
    let _ = std::fs::remove_file(&file);
    envs.extend([
        ("DATABASE_URL", format!("sqlite://{}?mode=rwc", file.display())),
        ("SEARCH_ENGINE", engine.to_owned()),
        ("SEARCH_PREFIX", format!("engine_{engine}_{}_", std::process::id())),
    ]);
    app::testing::configure().with_envs(envs).create()
}

fn database_file(engine: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("search-engine-{engine}-{}.sqlite", std::process::id()))
}

fn meili_app() -> Application {
    app_with("meilisearch", vec![("MEILISEARCH_HOST", std::env::var("MEILISEARCH_HOST").unwrap_or_default())])
}

pub(crate) fn sql_app() -> Application {
    app_with("database", Vec::new())
}

pub(crate) async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.assert_ok().json()["AccessToken"].as_str().unwrap().to_owned()
}

/// The genre added after the index's import, on an item the index already holds.
async fn relink() -> laravel::Result<()> {
    let drama = create!(Genre { id: uid(61), name: "Drama" }).await?;
    let item = Item::find_or_fail(uid(24)).await?;
    item.genres().attach([(&drama, joined!(ItemGenre { position: 0 }))]).await?;
    laravel::search::sync(&item).await
}

/// Each row's `Id` (`ItemId` for a hint) and the response's total, for a request as `token`'s user.
async fn answer(app: &Application, token: &str, path: &str) -> (u64, BTreeSet<String>) {
    let body = app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
    let rows = body["Items"].as_array().or_else(|| body["SearchHints"].as_array()).cloned().unwrap_or_default();
    let ids = rows.iter().filter_map(|row| row["Id"].as_str().or(row["ItemId"].as_str())).map(str::to_owned).collect();
    (body["TotalRecordCount"].as_u64().unwrap_or(0), ids)
}

/// The same films, shows, music, persons and playlists in each app, under fixed ids, for two users.
async fn seed() -> laravel::Result<(User, User)> {
    let (a, b) = (User::factory().create().await?, User::factory().create().await?);
    let films = create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let shows = create!(Library { id: uid(2), name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let music = create!(Library { id: uid(3), name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let (films, shows, music) = (films.id, shows.id, music.id);
    let names = |list: &[&str]| LazyJson::from(list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let heat = create!(Item { id: uid(10), library_id: films, kind: "Movie", name: "Heat", sort_name: Item::sort_key("Heat"), year: 1995, studios: names(&["Warner Bros."]), tags: names(&["Crime", "Classic"]) }).await?;
    create!(Item { id: uid(11), library_id: films, kind: "Movie", name: "Heat 2", sort_name: Item::sort_key("Heat 2"), year: 2009, tags: names(&["Crime"]) }).await?;
    create!(Item { id: uid(12), library_id: films, kind: "Movie", name: "Alien Heat", sort_name: Item::sort_key("Alien Heat"), year: 1979, studios: names(&["Universal"]), tags: names(&["Sci-Fi"]) }).await?;
    create!(Item { id: uid(13), library_id: films, kind: "Movie", name: "Hot Star", sort_name: Item::sort_key("Hot Star"), year: 1995, studios: names(&["Warner Bros.", "Universal"]), tags: names(&["Classic"]) }).await?;
    create!(Item { id: uid(20), library_id: shows, kind: "Series", name: "Severance", sort_name: Item::sort_key("Severance"), studios: names(&["Apple TV+"]), tags: names(&["Thriller"]) }).await?;
    create!(Item { id: uid(21), library_id: shows, parent_id: uid(20), series_id: uid(20), kind: "Season", name: "Season 1", sort_name: Item::sort_key("Season 1"), index_number: 1 }).await?;
    create!(Item { id: uid(22), library_id: shows, parent_id: uid(21), series_id: uid(20), kind: "Episode", name: "Heat Wave", sort_name: Item::sort_key("Heat Wave"), index_number: 1, parent_index_number: 1 }).await?;
    create!(Item { id: uid(23), library_id: shows, parent_id: uid(21), series_id: uid(20), kind: "Episode", name: "Good News", sort_name: Item::sort_key("Good News"), index_number: 2, parent_index_number: 1 }).await?;
    create!(Item { id: uid(24), library_id: shows, kind: "Series", name: "Heat Map", sort_name: Item::sort_key("Heat Map"), studios: names(&["Apple TV+"]) }).await?;
    create!(Item { id: uid(25), library_id: shows, parent_id: uid(24), series_id: uid(24), kind: "Season", name: "Season 1", sort_name: Item::sort_key("Season 1"), index_number: 1 }).await?;
    create!(Item { id: uid(26), library_id: shows, parent_id: uid(25), series_id: uid(24), kind: "Episode", name: "Heat Pump", sort_name: Item::sort_key("Heat Pump"), index_number: 1, parent_index_number: 1, tags: names(&["Thriller"]) }).await?;
    create!(Item { id: uid(30), library_id: music, kind: "MusicArtist", name: "Miles Davis", sort_name: Item::sort_key("Miles Davis") }).await?;
    create!(Item { id: uid(31), library_id: music, kind: "MusicArtist", name: "Joni Mitchell", sort_name: Item::sort_key("Joni Mitchell") }).await?;
    create!(Item { id: uid(32), library_id: music, kind: "MusicAlbum", name: "Heat Kind", sort_name: Item::sort_key("Heat Kind"), artists: names(&["Miles Davis"]), album_artist_list: names(&["Miles Davis"]) }).await?;
    create!(Item { id: uid(33), library_id: music, parent_id: uid(32), kind: "Audio", name: "So Heat", sort_name: Item::sort_key("So Heat"), index_number: 1, artists: names(&["Miles Davis"]) }).await?;
    create!(Item { id: uid(34), library_id: music, parent_id: uid(32), kind: "Audio", name: "Heat Dub", sort_name: Item::sort_key("Heat Dub"), index_number: 2, artists: names(&["Joni Mitchell"]) }).await?;
    create!(Item { id: uid(35), library_id: music, kind: "MusicAlbum", name: "Blue Star", sort_name: Item::sort_key("Blue Star"), artists: names(&["Joni Mitchell"]), album_artist_list: names(&["Joni Mitchell"]) }).await?;
    create!(Item { id: uid(36), library_id: music, parent_id: uid(35), kind: "Audio", name: "Star Track", sort_name: Item::sort_key("Star Track"), artists: names(&["Joni Mitchell", "Miles Davis"]) }).await?;
    let person = create!(Person { id: uid(40), name: "Jesse Heat" }).await?;
    heat.people().attach([(&person, joined!(ItemPerson { kind: "Actor" }))]).await?;
    let crime = create!(Genre { id: uid(60), name: "Crime" }).await?;
    heat.genres().attach([(&crime, joined!(ItemGenre { position: 0 }))]).await?;
    let set = create!(Item { id: uid(54), library_id: films, kind: "BoxSet", name: "Heat Set", sort_name: Item::sort_key("Heat Set") }).await?;
    set.members().attach(vec![uid(10), uid(12)]).await?;
    create!(Item { id: uid(50), kind: "Playlist", name: "Heat Mix", sort_name: Item::sort_key("Heat Mix"), open_access: true }).await?;
    create!(Item { id: uid(51), kind: "Playlist", name: "Heat Private A", sort_name: Item::sort_key("Heat Private A") }).await?;
    create!(Item { id: uid(52), kind: "Playlist", name: "Heat Private B", sort_name: Item::sort_key("Heat Private B") }).await?;
    create!(Item { id: uid(53), kind: "Playlist", name: "Heat Shared", sort_name: Item::sort_key("Heat Shared") }).await?;
    create!(PlaylistUser { playlist_id: uid(51), user_id: a.id, is_owner: true }).await?;
    create!(PlaylistUser { playlist_id: uid(52), user_id: b.id, is_owner: true }).await?;
    create!(PlaylistUser { playlist_id: uid(53), user_id: a.id }).await?;
    create!(PlaylistUser { playlist_id: uid(53), user_id: b.id }).await?;
    Ok((a, b))
}

pub(crate) async fn exercise(meili: &Application, sql: &Application) -> laravel::Result<()> {
    let (meili_users, sql_users) = (meili.scope(seed).await?, sql.scope(seed).await?);
    meili.command("search:index Item").await.assert_successful();
    meili.command("search:import Item").await.assert_successful();
    meili.command("search:index Person").await.assert_successful();
    meili.command("search:import Person").await.assert_successful();
    meili.scope(relink).await?;
    sql.scope(relink).await?;
    let studios = sql.get("/Studios").header("authorization", format!("MediaBrowser Token=\"{}\"", token(sql, &sql_users.0).await)).await.assert_ok().json();
    let warner = studios["Items"].as_array().unwrap().iter().find(|s| s["Name"] == "Warner Bros.").unwrap()["Id"].as_str().unwrap().to_owned();
    let (miles, joni, person) = (uid(30).simple(), uid(31).simple(), uid(40).simple());
    let (films, series, season, set) = (uid(1).simple(), uid(20).simple(), uid(21).simple(), uid(54).simple());
    let queries = [
        "/Items?searchTerm=heat&Recursive=true".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Limit=50".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&IncludeItemTypes=Movie".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&IncludeItemTypes=Playlist".to_owned(),
        "/Items?searchTerm=mix&Recursive=true".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Studios=Warner%20Bros.".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Studios=Warner%20Bros.%7CApple%20TV%2B".to_owned(),
        format!("/Items?searchTerm=heat&Recursive=true&StudioIds={warner}"),
        "/Items?searchTerm=heat&Recursive=true&Tags=Classic".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Tags=Crime%7CThriller".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Artists=Miles%20Davis".to_owned(),
        format!("/Items?searchTerm=heat&Recursive=true&ContributingArtistIds={joni}"),
        format!("/Items?searchTerm=heat&Recursive=true&ArtistIds={miles}"),
        format!("/Items?searchTerm=heat&Recursive=true&AlbumArtistIds={joni}"),
        format!("/Items?searchTerm=heat&Recursive=true&AlbumArtistIds={miles}"),
        "/Items?searchTerm=heat&Recursive=true&Genres=Crime".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&Genres=Crime%7CDrama".to_owned(),
        format!("/Items?searchTerm=heat&Recursive=true&ParentId={set}"),
        format!("/Items?searchTerm=heat&Recursive=true&PersonIds={person}"),
        "/Items?searchTerm=heat&Recursive=true&NameStartsWith=H".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&NameLessThan=H".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&NameStartsWithOrGreater=Hea".to_owned(),
        format!("/Items?searchTerm=heat&Recursive=true&ParentId={series}"),
        format!("/Items?searchTerm=heat&ParentId={series}"),
        format!("/Items?searchTerm=heat&ParentId={season}"),
        format!("/Items?searchTerm=heat&ParentId={films}"),
        format!("/Items?searchTerm=heat&Recursive=true&ParentId={films}"),
        "/Items?searchTerm=heat&Recursive=true&Years=1995".to_owned(),
        "/Items?searchTerm=heat&Recursive=true&IsPlayed=true".to_owned(),
        format!("/Items?searchTerm=heat&Recursive=true&Studios=Warner%20Bros.&Tags=Classic&Years=1995&ParentId={films}"),
        "/Search/Hints?searchTerm=heat".to_owned(),
        "/Search/Hints?searchTerm=heat&IncludeItemTypes=Movie".to_owned(),
    ];
    let tokens = [token(meili, &meili_users.0).await, token(meili, &meili_users.1).await, token(sql, &sql_users.0).await, token(sql, &sql_users.1).await];
    for _ in 0..300 {
        if answer(meili, &tokens[0], &queries[0]).await == answer(sql, &tokens[2], &queries[0]).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut mismatches = Vec::new();
    let mut heat_total = 0;
    for path in &queries {
        for (meili_token, sql_token) in [(&tokens[0], &tokens[2]), (&tokens[1], &tokens[3])] {
            let got = answer(meili, meili_token, path).await;
            let want = answer(sql, sql_token, path).await;
            if path == &queries[0] {
                heat_total = want.0;
            }
            if got != want {
                mismatches.push(format!("{path}: engine {got:?} != sql {want:?}"));
            }
        }
    }
    assert!(heat_total > 0, "the term matches nothing");
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    Ok(())
}

async fn run(meili: Application) -> laravel::Result<()> {
    if std::env::var("SEARCH_ENGINE_LIVE").is_err() {
        return Ok(());
    }
    let sql = sql_app();
    let outcome = exercise(&meili, &sql).await;
    meili.command("search:delete-index Item").await.assert_successful();
    meili.command("search:delete-index Person").await.assert_successful();
    let _ = std::fs::remove_file(database_file("database"));
    let _ = std::fs::remove_file(database_file("meilisearch"));
    outcome
}

#[laravel::test(app = meili_app)]
async fn engine_items_match_sql_items(app: Application) -> laravel::Result<()> {
    run(app).await
}

/// A document reads its relations as `Item::indexed` loads them, and reads none it doesn't load.
#[laravel::test(app = sql_app)]
async fn document_reads_only_loaded_relations(app: Application) -> laravel::Result<()> {
    app.scope(seed).await?;
    let query = || Item::query().filter(Item::id.eq(uid(10)));
    let unloaded = query().get().await?.remove(0);
    assert_eq!(unloaded.__fields()["genres"], serde_json::json!([]));
    let loaded = Item::indexed(query()).get().await?.remove(0);
    assert_eq!(loaded.__fields()["genres"], serde_json::json!(["Crime"]));
    assert_eq!(loaded.__fields()["collections"], serde_json::json!([uid(54).to_string()]));
    Ok(())
}
