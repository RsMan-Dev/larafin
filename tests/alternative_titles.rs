use crate::memory::memory_dir;
use std::collections::BTreeMap;

use larafin_jobs::IdentifyItem;
use larafin_db::{Item, Library, LazyJson, User};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::search_engine::token;

fn tmdb_app() -> Application {
    app::testing::configure().with_envs([("TMDB_API_KEY", "k"), ("TMDB_URL", "https://tmdb.test/3")]).create()
}

/// A media folder holding `alien/movie.nfo`, so that identifying `alien/alien.mkv` keeps its NFO's values.
fn nfo_app() -> Application {
    let root = std::env::temp_dir().join(format!("alternative-titles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("alien")).unwrap();
    std::fs::write(root.join("alien/movie.nfo"), "<movie><title>Alien</title></movie>").unwrap();
    app::testing::configure()
        .with_envs([("TMDB_API_KEY", "k"), ("TMDB_URL", "https://tmdb.test/3"), ("MEDIA_ROOT", root.to_str().unwrap())])
        .create()
}

/// The database engine on a file of its own: `app_with("database")` is `sql_app`, whose file other tests share.
fn database_app() -> Application {
    let file = memory_dir().join(format!("alternative-titles-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&file);
    app::testing::configure().with_envs([("DATABASE_URL", format!("sqlite://{}?mode=rwc", file.display())), ("SEARCH_ENGINE", "database".to_owned())]).create()
}

#[laravel::test(app = tmdb_app)]
async fn tmdb_titles_are_stored_in_order_without_blanks_duplicates_or_the_name(app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Spirited Away", "original_title": "Sen to Chihiro no kamikakushi", "release_date": "2001-07-20",
            "alternative_titles": { "titles": [
                { "iso_3166_1": "US", "title": "Spirited Away" },
                { "iso_3166_1": "FR", "title": "Le Voyage de Chihiro" },
                { "iso_3166_1": "XX", "title": "  " },
                { "iso_3166_1": "BR", "title": "Le voyage de chihiro" },
                { "iso_3166_1": "DE", "title": "Chihiro" } ] },
            "translations": { "translations": [
                { "iso_639_1": "de", "data": { "title": "Chihiros Reise ins Zauberland", "overview": "" } },
                { "iso_639_1": "ja", "data": { "title": "Sen to Chihiro no kamikakushi" } },
                { "iso_639_1": "ja", "data": { "title": "千と千尋の神隠し" } } ] } }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "spirited.2001", sort_name: "spirited" }).await?;
    app.post(format!("/Items/RemoteSearch/Apply/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "ProviderIds": { "Tmdb": "348" } })).await.assert_no_content();

    let stored = Item::find_or_fail(movie.id).await?;
    assert_eq!(stored.name, "Spirited Away");
    assert_eq!(stored.alternative_titles.as_deref().cloned().unwrap_or_default(), ["Le Voyage de Chihiro", "Chihiro", "Chihiros Reise ins Zauberland", "千と千尋の神隠し"]);
    Ok(())
}

#[laravel::test(app = nfo_app)]
async fn a_kept_nfo_keeps_the_titles_the_item_has(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien", "original_title": "Alien", "alternative_titles": { "titles": [{ "iso_3166_1": "FR", "title": "Alien, le huitième passager" }] } }))
        .prevent_stray_requests();
    let movie = create!(Item {
        kind: "Movie",
        name: "Alien",
        sort_name: "alien",
        path: Some("alien/alien.mkv".to_owned()),
        provider_ids: Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned())]))),
        alternative_titles: Some(LazyJson::from(vec!["Existing title".to_owned()])),
    })
    .await?;
    IdentifyItem { item_id: movie.id }.dispatch().await?;

    http.assert_sent(|r| r.url().contains("tmdb.test/3/movie/348"));
    let stored = Item::find_or_fail(movie.id).await?;
    assert_eq!(stored.alternative_titles.as_deref().cloned().unwrap_or_default(), ["Existing title"]);
    Ok(())
}

#[laravel::test(app = database_app)]
async fn a_search_by_an_alternative_title_finds_the_item(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let spirited = create!(Item {
        library_id: films.id,
        kind: "Movie",
        name: "Spirited Away",
        sort_name: larafin_db::SortRules::default().key("Spirited Away"),
        alternative_titles: Some(LazyJson::from(vec!["Le Voyage de Chihiro".to_owned()])),
    })
    .await?;
    create!(Item { library_id: films.id, kind: "Movie", name: "Heat", sort_name: larafin_db::SortRules::default().key("Heat") }).await?;

    let t = token(&app, &admin).await;
    let body = app.get("/Items?SearchTerm=chihiro").header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_ok().json();
    assert_eq!(body["TotalRecordCount"], 1, "{body}");
    assert_eq!(body["Items"][0]["Id"], spirited.id.simple().to_string(), "{body}");
    assert!(body["Items"][0].get("AlternativeTitles").is_none(), "{body}");
    Ok(())
}
