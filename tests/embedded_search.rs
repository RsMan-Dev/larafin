//! The embedded engine answers Jellyfin's item search as SQL does, and checks the cases SQL can't
//! run: typos, the last word as a prefix, and multi-key sorts. Its index lives in a fresh folder.

use laravel::db;
use laravel::model::{create, model};
use laravel::search::{self, Searchable};
use laravel::str::Uuid;
use laravel::testing::prelude::*;

use app::models::{Item, LazyJson, User};

use crate::search_engine::{app_with, exercise, sql_app, token};

/// The embedded app's token and the SQL app's token, for the same user name.
type Tokens = (String, String);

fn uid(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn id(n: u128) -> String {
    uid(n).simple().to_string()
}

fn embedded_app() -> Application {
    let dir = std::env::temp_dir().join(format!("search-embedded-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    app_with("embedded", vec![("SEARCH_EMBEDDED_PATH", dir.display().to_string())])
}

#[model(searchable(document = RungDocument))]
pub struct Rung {
    pub id: i64,
    pub title: String,
    pub a: i64,
    pub b: i64,
}

#[derive(search::Document)]
pub struct RungDocument {
    #[search]
    title: String,
    #[search(sortable)]
    a: i64,
    #[search(sortable)]
    b: i64,
}

impl From<&Rung> for RungDocument {
    fn from(rung: &Rung) -> Self {
        Self { title: rung.title.clone(), a: rung.a, b: rung.b }
    }
}

impl Searchable for Rung {}

/// Matrix films, one of each kind of match for `matrix`: exact, word prefix, and a suffix in a word.
async fn matrix() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    let films = uid(1);
    let names = |list: &[&str]| LazyJson::from(list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    create!(Item { id: uid(101), library_id: films, kind: "Movie", name: "Matrix", sort_name: Item::sort_key("Matrix"), year: 1999, tags: names(&["Sci-Fi"]) }).await?;
    create!(Item { id: uid(102), library_id: films, kind: "Movie", name: "The Matrix Reloaded", sort_name: Item::sort_key("The Matrix Reloaded"), year: 2003, tags: names(&["Sci-Fi", "Action"]) }).await?;
    create!(Item { id: uid(104), library_id: films, kind: "Movie", name: "Unmatrixed", sort_name: Item::sort_key("Unmatrixed"), year: 2015, tags: names(&["Drama"]) }).await?;
    Ok(user)
}

async fn rungs() -> laravel::Result<()> {
    db::default_connection()?
        .query("CREATE TABLE rungs (id INTEGER PRIMARY KEY, title TEXT NOT NULL, a INTEGER NOT NULL, b INTEGER NOT NULL)")
        .statement()
        .await?;
    for (id, a, b) in [(1, 2, 1), (2, 2, 3), (3, 1, 9), (4, 2, 3)] {
        create!(Rung { id, title: format!("rung {id}"), a, b }).await?;
    }
    Ok(())
}

/// The response's total and its items' ids, in the order the response gives them.
async fn ordered(app: &Application, token: &str, path: &str) -> (u64, Vec<String>) {
    let body = app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
    let rows = body["Items"].as_array().cloned().unwrap_or_default();
    (body["TotalRecordCount"].as_u64().unwrap_or(0), rows.iter().filter_map(|row| row["Id"].as_str().map(str::to_owned)).collect())
}

/// Both apps answer `path` the same way, the order included; the embedded app's answer is returned.
async fn same(app: &Application, sql: &Application, tokens: &Tokens, path: &str) -> (u64, Vec<String>) {
    let (embedded, truth) = (ordered(app, &tokens.0, path).await, ordered(sql, &tokens.1, path).await);
    assert_eq!(embedded, truth, "{path}");
    embedded
}

/// A one-letter typo in a word of five to eight letters still finds it. SQL has no typo tolerance, so
/// the answer is checked by hand.
async fn typo(app: &Application, tokens: &Tokens) {
    let (_, ids) = ordered(app, &tokens.0, "/Items?searchTerm=matirx&Recursive=true").await;
    assert!(ids.contains(&id(101)), "{ids:?}");
}

/// The last word of the terms is a prefix, and a suffix of a word finds it too.
async fn prefix_and_substring(app: &Application, sql: &Application, tokens: &Tokens) {
    same(app, sql, tokens, "/Items?searchTerm=matr&Recursive=true").await;
    same(app, sql, tokens, "/Items?searchTerm=trix&Recursive=true").await;
}

/// Jellyfin's order: exact, then word prefix, then the rest.
async fn relevance(app: &Application, sql: &Application, tokens: &Tokens) {
    let (_, ids) = same(app, sql, tokens, "/Items?searchTerm=matrix&Recursive=true").await;
    assert_eq!(ids, [id(101), id(102), id(104)]);
}

/// Array fields match when one element does.
async fn arrays(app: &Application, sql: &Application, tokens: &Tokens) {
    same(app, sql, tokens, "/Items?searchTerm=matrix&Recursive=true&Tags=Sci-Fi").await;
    let (_, ids) = same(app, sql, tokens, "/Items?searchTerm=matrix&Recursive=true&Tags=Action").await;
    assert_eq!(ids, [id(102)]);
}

/// The ids a text search and a condition keep, sorted.
async fn keys(condition: db::Condition) -> laravel::Result<Vec<Uuid>> {
    let mut keys = Item::search("matrix").filter(condition).keys().await?;
    keys.sort_unstable();
    Ok(keys)
}

/// `ne` and `not_in` on a text search, through the search API, answered by each app the same way.
async fn negations(app: &Application, sql: &Application) -> laravel::Result<()> {
    let cases = [(Item::year.ne(1999), vec![uid(102), uid(104)]), (Item::year.is_not_in([1999, 2003]), vec![uid(104)])];
    for (case, expected) in cases {
        assert_eq!(app.scope({ let case = case.clone(); move || keys(case) }).await?, expected);
        assert_eq!(sql.scope(move || keys(case)).await?, expected);
    }
    Ok(())
}

/// Pages: the total counts every match, and page two is the second item.
async fn paging(app: &Application, sql: &Application, tokens: &Tokens) {
    let (total, ids) = same(app, sql, tokens, "/Items?searchTerm=matrix&Recursive=true&Limit=1&StartIndex=1").await;
    assert_eq!((total, ids.len()), (3, 1));
}

/// Multi-key sort, descending: the first key, then the second, ties by id.
async fn sorted() -> laravel::Result<()> {
    let keys = Rung::search("").order_by(Rung::a.desc()).order_by(Rung::b.desc()).keys().await?;
    assert_eq!(keys, [2, 4, 1, 3]);
    Ok(())
}

#[laravel::test(app = embedded_app)]
async fn embedded_matches_sql_and_the_extra_cases(app: Application) -> laravel::Result<()> {
    let sql = sql_app();
    let outcome: laravel::Result<()> = async {
        exercise(&app, &sql).await?;
        let (user, sql_user) = (app.scope(matrix).await?, sql.scope(matrix).await?);
        let tokens = (token(&app, &user).await, token(&sql, &sql_user).await);
        app.command("search:import Item").await.assert_successful();
        app.scope(rungs).await?;
        app.command("search:index Rung").await.assert_successful();
        app.command("search:import Rung").await.assert_successful();
        typo(&app, &tokens).await;
        prefix_and_substring(&app, &sql, &tokens).await;
        relevance(&app, &sql, &tokens).await;
        arrays(&app, &sql, &tokens).await;
        negations(&app, &sql).await?;
        paging(&app, &sql, &tokens).await;
        sorted().await
    }
    .await;
    app.command("search:delete-index Item").await.assert_successful();
    app.command("search:delete-index Person").await.assert_successful();
    app.command("search:delete-index Rung").await.assert_successful();
    outcome
}
