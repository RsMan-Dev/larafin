//! Jellyfin's item search through Meilisearch returns the items SQL returns, filter by filter. Set
//! `SEARCH_ENGINE_LIVE=1` with `MEILISEARCH_HOST` to run it.

use std::collections::BTreeSet;
use std::time::Duration;

use app::models::{Genre, Item, ItemGenre, ItemPerson, Library, LazyJson, Person, PlaylistEntry, PlaylistUser, User, UserPolicy};
use laravel::db;
use laravel::model::{create, joined, update};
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
    let heat = create!(Item { id: uid(10), library_id: films, kind: "Movie", name: "Heat", sort_name: app::models::SortRules::default().key("Heat"), year: 1995, studios: names(&["Warner Bros."]), tags: names(&["Crime", "Classic"]) }).await?;
    create!(Item { id: uid(11), library_id: films, kind: "Movie", name: "Heat 2", sort_name: app::models::SortRules::default().key("Heat 2"), year: 2009, tags: names(&["Crime"]) }).await?;
    create!(Item { id: uid(12), library_id: films, kind: "Movie", name: "Alien Heat", sort_name: app::models::SortRules::default().key("Alien Heat"), year: 1979, studios: names(&["Universal"]), tags: names(&["Sci-Fi"]) }).await?;
    create!(Item { id: uid(13), library_id: films, kind: "Movie", name: "Hot Star", sort_name: app::models::SortRules::default().key("Hot Star"), year: 1995, studios: names(&["Warner Bros.", "Universal"]), tags: names(&["Classic"]) }).await?;
    create!(Item { id: uid(20), library_id: shows, kind: "Series", name: "Severance", sort_name: app::models::SortRules::default().key("Severance"), studios: names(&["Apple TV+"]), tags: names(&["Thriller"]) }).await?;
    create!(Item { id: uid(21), library_id: shows, parent_id: uid(20), series_id: uid(20), kind: "Season", name: "Season 1", sort_name: app::models::SortRules::default().key("Season 1"), index_number: 1 }).await?;
    create!(Item { id: uid(22), library_id: shows, parent_id: uid(21), series_id: uid(20), kind: "Episode", name: "Heat Wave", sort_name: app::models::SortRules::default().key("Heat Wave"), index_number: 1, parent_index_number: 1 }).await?;
    create!(Item { id: uid(23), library_id: shows, parent_id: uid(21), series_id: uid(20), kind: "Episode", name: "Good News", sort_name: app::models::SortRules::default().key("Good News"), index_number: 2, parent_index_number: 1 }).await?;
    create!(Item { id: uid(24), library_id: shows, kind: "Series", name: "Heat Map", sort_name: app::models::SortRules::default().key("Heat Map"), studios: names(&["Apple TV+"]) }).await?;
    create!(Item { id: uid(25), library_id: shows, parent_id: uid(24), series_id: uid(24), kind: "Season", name: "Season 1", sort_name: app::models::SortRules::default().key("Season 1"), index_number: 1 }).await?;
    create!(Item { id: uid(26), library_id: shows, parent_id: uid(25), series_id: uid(24), kind: "Episode", name: "Heat Pump", sort_name: app::models::SortRules::default().key("Heat Pump"), index_number: 1, parent_index_number: 1, tags: names(&["Thriller"]) }).await?;
    create!(Item { id: uid(30), library_id: music, kind: "MusicArtist", name: "Miles Davis", sort_name: app::models::SortRules::default().key("Miles Davis") }).await?;
    create!(Item { id: uid(31), library_id: music, kind: "MusicArtist", name: "Joni Mitchell", sort_name: app::models::SortRules::default().key("Joni Mitchell") }).await?;
    create!(Item { id: uid(32), library_id: music, kind: "MusicAlbum", name: "Heat Kind", sort_name: app::models::SortRules::default().key("Heat Kind"), artists: names(&["Miles Davis"]), album_artist_list: names(&["Miles Davis"]) }).await?;
    create!(Item { id: uid(33), library_id: music, parent_id: uid(32), kind: "Audio", name: "So Heat", sort_name: app::models::SortRules::default().key("So Heat"), index_number: 1, artists: names(&["Miles Davis"]) }).await?;
    create!(Item { id: uid(34), library_id: music, parent_id: uid(32), kind: "Audio", name: "Heat Dub", sort_name: app::models::SortRules::default().key("Heat Dub"), index_number: 2, artists: names(&["Joni Mitchell"]) }).await?;
    create!(Item { id: uid(35), library_id: music, kind: "MusicAlbum", name: "Blue Star", sort_name: app::models::SortRules::default().key("Blue Star"), artists: names(&["Joni Mitchell"]), album_artist_list: names(&["Joni Mitchell"]) }).await?;
    create!(Item { id: uid(36), library_id: music, parent_id: uid(35), kind: "Audio", name: "Star Track", sort_name: app::models::SortRules::default().key("Star Track"), artists: names(&["Joni Mitchell", "Miles Davis"]) }).await?;
    let person = create!(Person { id: uid(40), name: "Jesse Heat" }).await?;
    heat.people().attach([(&person, joined!(ItemPerson { kind: "Actor" }))]).await?;
    let crime = create!(Genre { id: uid(60), name: "Crime" }).await?;
    heat.genres().attach([(&crime, joined!(ItemGenre { position: 0 }))]).await?;
    let set = create!(Item { id: uid(54), library_id: films, kind: "BoxSet", name: "Heat Set", sort_name: app::models::SortRules::default().key("Heat Set") }).await?;
    set.members().attach(vec![uid(10), uid(12)]).await?;
    create!(Item { id: uid(50), kind: "Playlist", name: "Heat Mix", sort_name: app::models::SortRules::default().key("Heat Mix"), open_access: true }).await?;
    create!(Item { id: uid(51), kind: "Playlist", name: "Heat Private A", sort_name: app::models::SortRules::default().key("Heat Private A") }).await?;
    create!(Item { id: uid(52), kind: "Playlist", name: "Heat Private B", sort_name: app::models::SortRules::default().key("Heat Private B") }).await?;
    create!(Item { id: uid(53), kind: "Playlist", name: "Heat Shared", sort_name: app::models::SortRules::default().key("Heat Shared") }).await?;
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

/// Every rule of a restricted user over one library: a rated film, an unrated one, a TV-MA series with its unrated
/// season and episode, a tagged artist with its album and track, BoxSets and playlists; one user per rule.
async fn restricted_seed() -> laravel::Result<Vec<User>> {
    let films = create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let shows = create!(Library { id: uid(2), name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let music = create!(Library { id: uid(3), name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let (films, shows, music) = (films.id, shows.id, music.id);
    let names = |list: &[&str]| LazyJson::from(list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    create!(Item { id: uid(10), library_id: films, kind: "Movie", name: "Rated", sort_name: app::models::SortRules::default().key("Rated"), official_rating: Some("R".to_string()) }).await?;
    create!(Item { id: uid(11), library_id: films, kind: "Movie", name: "Plain", sort_name: app::models::SortRules::default().key("Plain") }).await?;
    create!(Item { id: uid(12), library_id: shows, kind: "Series", name: "Grown", sort_name: app::models::SortRules::default().key("Grown"), official_rating: Some("TV-MA".to_string()) }).await?;
    create!(Item { id: uid(13), library_id: shows, parent_id: uid(12), series_id: uid(12), kind: "Season", name: "Season 1", sort_name: app::models::SortRules::default().key("Season 1"), index_number: 1 }).await?;
    create!(Item { id: uid(14), library_id: shows, parent_id: uid(13), series_id: uid(12), kind: "Episode", name: "Pilot", sort_name: app::models::SortRules::default().key("Pilot"), index_number: 1, parent_index_number: 1 }).await?;
    create!(Item { id: uid(20), library_id: music, kind: "MusicArtist", name: "Artist", sort_name: app::models::SortRules::default().key("Artist"), tags: names(&["adult"]) }).await?;
    create!(Item { id: uid(21), library_id: music, parent_id: uid(20), kind: "MusicAlbum", name: "Album", sort_name: app::models::SortRules::default().key("Album") }).await?;
    create!(Item { id: uid(22), library_id: music, parent_id: uid(21), kind: "Audio", name: "Track", sort_name: app::models::SortRules::default().key("Track"), index_number: 1 }).await?;
    let rated_set = create!(Item { id: uid(54), library_id: films, kind: "BoxSet", name: "Rated Set", sort_name: app::models::SortRules::default().key("Rated Set") }).await?;
    rated_set.members().attach(vec![uid(10)]).await?;
    let shows_set = create!(Item { id: uid(56), library_id: films, kind: "BoxSet", name: "Shows Set", sort_name: app::models::SortRules::default().key("Shows Set") }).await?;
    shows_set.members().attach(vec![uid(12)]).await?;
    create!(Item { id: uid(55), library_id: films, kind: "BoxSet", name: "Empty Set", sort_name: app::models::SortRules::default().key("Empty Set") }).await?;
    let policies = [
        UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() },
        UserPolicy { allowed_tags: vec!["adult".into()], ..Default::default() },
        UserPolicy { max_parental_rating: Some(13), ..Default::default() },
        UserPolicy { block_unrated_items: vec!["Movie".into()], ..Default::default() },
        UserPolicy { enable_all_folders: false, enabled_folders: vec![films.simple().to_string()], ..Default::default() },
        UserPolicy { blocked_tags: vec!["adult".into()], max_parental_rating: Some(13), ..Default::default() },
    ];
    let mut users = Vec::new();
    for policy in policies {
        let mut user = User::factory().create().await?;
        update!(user { policy: Some(policy) }).await?;
        users.push(user);
    }
    create!(Item { id: uid(50), kind: "Playlist", name: "Mine", sort_name: app::models::SortRules::default().key("Mine") }).await?;
    create!(Item { id: uid(51), kind: "Playlist", name: "Theirs", sort_name: app::models::SortRules::default().key("Theirs") }).await?;
    create!(Item { id: uid(52), kind: "Playlist", name: "Open", sort_name: app::models::SortRules::default().key("Open"), open_access: true }).await?;
    create!(PlaylistUser { playlist_id: uid(50), user_id: users[0].id, is_owner: true }).await?;
    create!(PlaylistUser { playlist_id: uid(51), user_id: users[1].id, is_owner: true }).await?;
    create!(PlaylistEntry { playlist_id: uid(50), item_id: uid(10), position: 0 }).await?;
    create!(PlaylistEntry { playlist_id: uid(51), item_id: uid(11), position: 0 }).await?;
    create!(PlaylistEntry { playlist_id: uid(52), item_id: uid(11), position: 0 }).await?;
    Ok(users)
}

/// Each restricted user sees the same items through the embedded engine as through SQL.
#[laravel::test(app = sql_app)]
async fn restricted_users_see_the_same_through_the_engine(sql: Application) -> laravel::Result<()> {
    let dir = std::env::temp_dir().join(format!("search-engine-restricted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let result = restricted_parity(&sql, &dir).await;
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(database_file("embedded"));
    result
}

async fn restricted_parity(sql: &Application, dir: &std::path::Path) -> laravel::Result<()> {
    let engine = app_with("embedded", vec![("SEARCH_EMBEDDED_PATH", dir.display().to_string())]);
    let (engine_users, sql_users) = (engine.scope(restricted_seed).await?, sql.scope(restricted_seed).await?);
    engine.command("search:index Item").await.assert_successful();
    engine.command("search:import Item").await.assert_successful();
    // Written past the index in both databases, so an engine answer without them proves the engine ran. `plain` has
    // no tag and is rated G (the lowest score, 0): all but user 1, whose `allowed_tags` is "adult". `adult` is hidden from user 0.
    let at = laravel::time::Timestamp::from_second(1_700_000_000)?;
    let row = |n: u128, tags: &str| db::values! { id: uid(n), library_id: uid(1), kind: "Movie", name: "Sentinel", sort_name: "sentinel", search_name: "sentinel", official_rating: "G", clean_tags: tags, inherited_tags: tags, inherited_rating_value: 0, inherited_rating_sub_value: 0, created_at: at, updated_at: at };
    let sentinels = [uid(60).simple().to_string(), uid(61).simple().to_string()];
    engine.scope(|| async { db::table("items").insert(vec![row(60, "[]"), row(61, "[\"adult\"]")]).await }).await?;
    sql.scope(|| async { db::table("items").insert(vec![row(60, "[]"), row(61, "[\"adult\"]")]).await }).await?;
    let path = "/Items?Recursive=true&Limit=100";
    let hidden = |n: u128| uid(n).simple().to_string();
    for (n, (engine_user, sql_user)) in engine_users.iter().zip(&sql_users).enumerate() {
        let (_, engine_ids) = answer(&engine, &token(&engine, engine_user).await, path).await;
        let (_, mut sql_ids) = answer(sql, &token(sql, sql_user).await, path).await;
        assert!(!sql_ids.is_empty(), "user {n} sees nothing");
        assert!(sentinels.iter().any(|s| sql_ids.contains(s)), "user {n}: SQL shows no sentinel");
        assert!(sentinels.iter().all(|s| !engine_ids.contains(s)), "user {n}: the engine answered with a sentinel");
        sql_ids.retain(|id| !sentinels.contains(id));
        assert_eq!(engine_ids, sql_ids, "user {n}");
        match n {
            0 => assert!(!sql_ids.contains(&hidden(20)) && !sql_ids.contains(&hidden(22)), "the tagged artist and its track show"),
            2 => assert!(!sql_ids.contains(&hidden(10)) && !sql_ids.contains(&hidden(14)), "the rated film or episode shows"),
            _ => {}
        }
    }
    engine.command("search:delete-index Item").await.assert_successful();
    Ok(())
}

const FACET_PATHS: [&str; 4] = ["/Items/Filters?Recursive=true", "/Items/Filters2?Recursive=true", "/Genres?Recursive=true", "/Studios?Recursive=true"];

async fn facet_body(app: &Application, token: &str, path: &str) -> serde_json::Value {
    app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json()
}

async fn seed_users() -> laravel::Result<Vec<User>> {
    let (a, b) = seed().await?;
    Ok(vec![a, b])
}

/// A row added after the index: its studio, tag, year and genre reach SQL only.
async fn sentinel() -> laravel::Result<()> {
    let names = |list: &[&str]| LazyJson::from(list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    create!(Item { id: uid(60), library_id: uid(1), kind: "Movie", name: "Sentinel", sort_name: app::models::SortRules::default().key("Sentinel"), year: 1812, studios: names(&["SentinelStudio"]), tags: names(&["SentinelTag"]) }).await?;
    let genre = create!(Genre { id: uid(61), name: "SentinelGenre" }).await?;
    Item::find_or_fail(uid(60)).await?.genres().attach([(&genre, joined!(ItemGenre { position: 0 }))]).await?;
    Ok(())
}

/// The facet routes answer the same from the embedded index as from SQL before a row is added to SQL alone.
#[laravel::test(app = sql_app)]
async fn facet_routes_match_sql(sql: Application) -> laravel::Result<()> {
    run_facets(&sql, seed_users, "facets").await
}

#[laravel::test(app = sql_app)]
async fn restricted_facet_routes_match_sql(sql: Application) -> laravel::Result<()> {
    run_facets(&sql, restricted_seed, "restricted-facets").await
}

async fn run_facets<F: std::future::Future<Output = laravel::Result<Vec<User>>>>(sql: &Application, users: fn() -> F, name: &str) -> laravel::Result<()> {
    let dir = std::env::temp_dir().join(format!("search-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let result = facet_parity(sql, &dir, users).await;
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(database_file("embedded"));
    result
}

async fn facet_parity<F: std::future::Future<Output = laravel::Result<Vec<User>>>>(sql: &Application, dir: &std::path::Path, users: fn() -> F) -> laravel::Result<()> {
    let engine = app_with("embedded", vec![("SEARCH_EMBEDDED_PATH", dir.display().to_string())]);
    let (engine_users, sql_users) = (engine.scope(users).await?, sql.scope(users).await?);
    engine.command("search:index Item").await.assert_successful();
    engine.command("search:import Item").await.assert_successful();
    let mut before = Vec::new();
    for user in &sql_users {
        let token = token(sql, user).await;
        for path in FACET_PATHS {
            before.push(facet_body(sql, &token, path).await);
        }
    }
    sql.scope(sentinel).await?;
    for (n, engine_user) in engine_users.iter().enumerate() {
        let engine_token = token(&engine, engine_user).await;
        for (i, path) in FACET_PATHS.iter().enumerate() {
            let want = &before[n * FACET_PATHS.len() + i];
            assert_eq!(&facet_body(&engine, &engine_token, path).await, want, "user {n} {path}: the engine differs from SQL");
        }
    }
    engine.command("search:delete-index Item").await.assert_successful();
    Ok(())
}
