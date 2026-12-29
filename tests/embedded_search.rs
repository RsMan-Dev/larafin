//! The embedded engine answers Jellyfin's item search as SQL does, and checks the cases SQL can't
//! run: typos, the last word as a prefix, and multi-key sorts. Its index lives in a fresh folder.

use crate::memory::memory_dir;
use std::future::Future;
use std::time::Instant;

use laravel::db;
use laravel::model::{create, model, update};
use laravel::search::{self, Searchable};
use laravel::str::Uuid;
use laravel::testing::prelude::*;

use larafin_db::{Item, LazyJson, Library, PlaylistEntry, User, UserItem};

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
    // A folder per app, as each has its own database.
    static APPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = APPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = memory_dir().join(format!("search-embedded-{}-{n}", std::process::id()));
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
    create!(Item { id: uid(101), library_id: films, kind: "Movie", name: "Matrix", sort_name: larafin_db::SortRules::default().key("Matrix"), year: 1999, tags: names(&["Sci-Fi"]) }).await?;
    create!(Item { id: uid(102), library_id: films, kind: "Movie", name: "The Matrix Reloaded", sort_name: larafin_db::SortRules::default().key("The Matrix Reloaded"), year: 2003, tags: names(&["Sci-Fi", "Action"]) }).await?;
    create!(Item { id: uid(104), library_id: films, kind: "Movie", name: "Unmatrixed", sort_name: larafin_db::SortRules::default().key("Unmatrixed"), year: 2015, tags: names(&["Drama"]) }).await?;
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

/// A word one typo from `matrix` in its prefix, added after the checks above: it comes after the exact match.
async fn matrimony() -> laravel::Result<()> {
    create!(Item { id: uid(105), library_id: uid(1), kind: "Movie", name: "Matrimony", sort_name: larafin_db::SortRules::default().key("Matrimony"), year: 2011, tags: LazyJson::from(vec!["Comedy".to_string()]) }).await?;
    Ok(())
}

/// A typo in the last word, as a prefix, finds Matrimony last, behind Unmatrixed's exact word in the same score;
/// `trix` finds Matrix inside a word.
async fn typo_prefix(app: &Application, tokens: &Tokens) {
    let (_, ids) = ordered(app, &tokens.0, "/Items?searchTerm=matrix&Recursive=true").await;
    assert_eq!(ids, [id(101), id(102), id(104), id(105)]);
    let (_, ids) = ordered(app, &tokens.0, "/Items?searchTerm=trix&Recursive=true").await;
    assert!(ids.contains(&id(101)), "{ids:?}");
}

/// `matr` finds Matrix and Matrimony: the shorter suffix, Matrix, ranks first.
async fn suffix_order(app: &Application, tokens: &Tokens) {
    let (_, ids) = ordered(app, &tokens.0, "/Items?searchTerm=matr&Recursive=true").await;
    let at = |n| ids.iter().position(|hit| *hit == id(n));
    assert!(matches!((at(101), at(105)), (Some(matrix), Some(matrimony)) if matrix < matrimony), "{ids:?}");
}

/// The engine's time per search: each query runs 200 times, and the average and 95th percentile are printed in µs.
async fn timed<T, F, Fut>(label: &str, mut run: F) -> laravel::Result<()>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    let mut micros = Vec::with_capacity(200);
    for _ in 0..200 {
        let started = Instant::now();
        run().await?;
        micros.push(started.elapsed().as_nanos() as f64 / 1_000.0);
    }
    micros.sort_by(f64::total_cmp);
    let mean = micros.iter().sum::<f64>() / micros.len() as f64;
    let p95 = micros[(micros.len() * 95).div_ceil(100) - 1];
    println!("{label:<12} avg {mean:>10.1} µs  p95 {p95:>10.1} µs");
    Ok(())
}

/// 8000 items: names of a small word list, a year and a genre, from a fixed sequence.
async fn seed_bench() -> laravel::Result<()> {
    const WORDS: [&str; 16] = ["The", "Dark", "Matrix", "Matrimony", "Night", "Road", "Star", "Lost", "City", "Ocean", "Red", "Garden", "Secret", "Silent", "Hunter", "Winter"];
    const GENRES: [&str; 4] = ["Sci-Fi", "Action", "Drama", "Comedy"];
    let mut next = {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % 1_000_000) as usize
        }
    };
    create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    for n in 0..8000u128 {
        let count = 1 + next() % 3;
        let name = (0..count).map(|_| WORDS[next() % WORDS.len()]).collect::<Vec<_>>().join(" ");
        let year = 1950 + (next() % 75) as i32;
        let genre = GENRES[next() % GENRES.len()].to_string();
        create!(Item { id: uid(10_000 + n), library_id: uid(1), kind: "Movie", name: name.clone(), sort_name: larafin_db::SortRules::default().key(&name), year, tags: LazyJson::from(vec![genre]) }).await?;
    }
    Ok(())
}

async fn bench() -> laravel::Result<()> {
    for term in ["ma", "matr", "matrix", "matirx", "the dark", "zzzz"] {
        println!("{term}: {} hits", Item::search(term).limit(10000).keys().await?.len());
        timed(term, || Item::search(term).limit(100).keys()).await?;
    }
    Ok(())
}

#[laravel::test(app = embedded_app)]
#[ignore = "a benchmark: cargo test --release --test suite embedded_bench -- --ignored --nocapture"]
async fn embedded_bench(app: Application) -> laravel::Result<()> {
    let started = Instant::now();
    app.scope(seed_bench).await?;
    println!("seed+index {:?}", started.elapsed());
    // Each create was written to the index without a commit of its own: the search commits them first.
    let indexed = app.scope(|| Item::search("").limit(10000).keys()).await?;
    assert_eq!(indexed.len(), 8000);
    let started = Instant::now();
    app.command("search:import Item").await.assert_successful();
    println!("import {:?}", started.elapsed());
    let outcome = app.scope(bench).await;
    app.command("search:delete-index Item").await.assert_successful();
    outcome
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
        app.scope(matrimony).await?;
        app.command("search:import Item").await.assert_successful();
        typo_prefix(&app, &tokens).await;
        suffix_order(&app, &tokens).await;
        sorted().await
    }
    .await;
    app.command("search:delete-index Item").await.assert_successful();
    app.command("search:delete-index Person").await.assert_successful();
    app.command("search:delete-index Rung").await.assert_successful();
    outcome
}

/// Films of varied names and years, a user who has seen, favourited or resumed some, and a playlist of two.
async fn listing() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    let films = uid(1);
    create!(Library { id: films, name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let titles = [("Alien", 1979), ("Blade Runner", 1982), ("Dune", 2021), ("Gladiator", 2000), ("Heat", 1995), ("Memento", 2000), ("Arrival", 2016), ("Matrix", 1999), ("Zodiac", 2007), ("The Thing", 1982)];
    for (n, (name, year)) in titles.into_iter().enumerate() {
        create!(Item { id: uid(300 + n as u128), library_id: films, kind: "Movie", name: name.to_string(), sort_name: larafin_db::SortRules::default().key(name), year }).await?;
    }
    create!(UserItem { user_id: user.id, item_id: uid(300), played: true }).await?;
    create!(UserItem { user_id: user.id, item_id: uid(301), position_ms: 60_000 }).await?;
    create!(UserItem { user_id: user.id, item_id: uid(302), is_favorite: true }).await?;
    create!(UserItem { user_id: user.id, item_id: uid(304), played: true, is_favorite: true }).await?;
    create!(UserItem { user_id: user.id, item_id: uid(307), position_ms: 1_000 }).await?;
    create!(Item { id: uid(400), library_id: films, kind: "Playlist", name: "Night", sort_name: larafin_db::SortRules::default().key("Night"), open_access: true }).await?;
    create!(PlaylistEntry { playlist_id: uid(400), item_id: uid(306), position: 1 }).await?;
    create!(PlaylistEntry { playlist_id: uid(400), item_id: uid(309), position: 2 }).await?;
    // A set kept in another library, which the films' library lists for its member.
    create!(Library { id: uid(2), name: "Sets", kind: "boxsets", paths: laravel::db::Json(vec!["/media/sets".into()]) }).await?;
    let set = create!(Item { id: uid(500), library_id: uid(2), kind: "BoxSet", name: "Classics", sort_name: larafin_db::SortRules::default().key("Classics") }).await?;
    set.members().attach(vec![uid(300)]).await?;
    Ok(user)
}

/// The engine's listing answers `/Items` with filters, sorts and pages as SQL does, the totals included.
#[laravel::test(app = embedded_app)]
async fn embedded_listing_matches_sql(app: Application) -> laravel::Result<()> {
    let sql = sql_app();
    let outcome: laravel::Result<()> = async {
        let (user, sql_user) = (app.scope(listing).await?, sql.scope(listing).await?);
        let tokens = (token(&app, &user).await, token(&sql, &sql_user).await);
        app.command("search:index Item").await.assert_successful();
        app.command("search:import Item").await.assert_successful();
        let playlist = id(400);
        for path in [
            "/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=SortName&Limit=5&StartIndex=3".to_owned(),
            "/Items?Recursive=true&SortBy=ProductionYear&SortOrder=Descending&Limit=4".to_owned(),
            "/Items?Recursive=true&Filters=IsPlayed&Limit=5".to_owned(),
            "/Items?Recursive=true&Filters=IsUnplayed&Limit=5".to_owned(),
            "/Items?Recursive=true&Filters=IsFavorite&Limit=5".to_owned(),
            "/Items?Recursive=true&Filters=IsResumable&Limit=5".to_owned(),
            "/Items?Recursive=true&Years=1979,2000&Limit=5".to_owned(),
            format!("/Items?Recursive=true&ParentId={playlist}&Limit=5"),
            format!("/Items?Recursive=true&ParentId={}&SortBy=SortName,ProductionYear&Limit=20", uid(1)),
            format!("/Items?Recursive=true&ParentId={}&IncludeItemTypes=Movie&SortBy=SortName&Limit=20", uid(1)),
            format!("/Items?Recursive=true&ParentId={}&IncludeItemTypes=Movie&SortBy=SortName", uid(1)),
        ] {
            same(&app, &sql, &tokens, &path).await;
        }
        Ok(())
    }
    .await;
    app.command("search:delete-index Item").await.assert_successful();
    outcome
}

/// The median of five runs of a search, in µs, and its number of keys.
async fn median(term: &str) -> laravel::Result<(f64, usize)> {
    let mut micros = Vec::new();
    let mut found = 0;
    for _ in 0..5 {
        let started = Instant::now();
        found = Item::search(term).limit(100).keys().await?.len();
        micros.push(started.elapsed().as_nanos() as f64 / 1_000.0);
    }
    micros.sort_by(f64::total_cmp);
    Ok((micros[2], found))
}

/// The same 8000 films in the embedded engine and in a meilisearch at `MEILISEARCH_HOST`, a few searches each.
#[laravel::test(app = embedded_app)]
#[ignore = "a comparison: MEILISEARCH_HOST=... cargo test --release --test suite embedded_against_meilisearch -- --ignored --nocapture"]
async fn embedded_against_meilisearch(app: Application) -> laravel::Result<()> {
    let host = std::env::var("MEILISEARCH_HOST").unwrap_or_default();
    let meili = app_with("meilisearch", vec![("MEILISEARCH_HOST", host.clone())]);
    for engine in [&app, &meili] {
        engine.scope(seed_bench).await?;
        engine.command("search:import Item").await.assert_successful();
    }
    // Meilisearch indexes in the background: wait for its queue to empty.
    loop {
        let tasks = laravel::http::client::get(format!("{host}/tasks?statuses=enqueued,processing&limit=1")).await.map_err(|_| laravel::abort(502))?.json::<serde_json::Value>().map_err(|_| laravel::abort(502))?;
        if tasks["total"].as_u64() == Some(0) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    for term in ["ma", "matrix", "matirx", "the dark", "secret garden", "zzzz"] {
        let (embedded, hits) = app.scope(|| median(term)).await?;
        let (other, other_hits) = meili.scope(|| median(term)).await?;
        println!("{term:<14} embedded {embedded:>8.0} µs ({hits:>3} keys)  meilisearch {other:>8.0} µs ({other_hits:>3} keys)");
    }
    for engine in [&app, &meili] {
        engine.command("search:delete-index Item").await.assert_successful();
    }
    Ok(())
}

/// Real titles searched by part, with typos or a wrong word: the title meant comes first.
#[laravel::test(app = embedded_app)]
async fn embedded_partial_titles(app: Application) -> laravel::Result<()> {
    const TITLES: [&str; 32] = [
        "The Lord of the Rings: The Fellowship of the Ring", "The Lord of the Rings: The Two Towers", "The Lord of the Rings: The Return of the King",
        "The Hobbit: An Unexpected Journey", "The Hobbit: The Desolation of Smaug", "The Dark Knight", "The Dark Knight Rises", "Batman Begins",
        "The Dark Crystal", "Dark City", "Star Wars: The Empire Strikes Back", "Star Wars: Return of the Jedi", "Star Wars: A New Hope",
        "Harry Potter and the Philosopher's Stone", "Harry Potter and the Chamber of Secrets", "Harry Potter and the Prisoner of Azkaban",
        "The Matrix", "The Matrix Reloaded", "The Matrix Revolutions", "Pirates of the Caribbean: The Curse of the Black Pearl",
        "Pirates of the Caribbean: Dead Man's Chest", "Back to the Future", "Back to the Future Part II", "Return to Oz", "The King's Speech",
        "The Lion King", "King Kong", "Kingdom of Heaven", "The Ring", "Ring of Fire", "The Return", "Lord of War",
    ];
    app.scope(|| async {
        create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
        for (n, name) in TITLES.iter().enumerate() {
            create!(Item { id: uid(10 + n as u128), library_id: uid(1), kind: "Movie", name: name.to_string(), sort_name: larafin_db::SortRules::default().key(name) }).await?;
        }
        let names: std::collections::HashMap<Uuid, &str> = TITLES.iter().enumerate().map(|(n, name)| (uid(10 + n as u128), *name)).collect();
        let first = [
            ("dark knight", "The Dark Knight"),
            ("return king", "The Lord of the Rings: The Return of the King"),
            ("harry poter azkaban", "Harry Potter and the Prisoner of Azkaban"),
            ("pirates of the caribbean dead man", "Pirates of the Caribbean: Dead Man's Chest"),
            ("lord of the rings return of the king batman", "The Lord of the Rings: The Return of the King"),
            ("the ring", "The Ring"),
        ];
        for (term, title) in first {
            let keys = Item::search(term).limit(1).keys().await?;
            assert_eq!(keys.first().map(|key| names[key]), Some(title), "{term}");
        }
        let kings = Item::search("king").limit(4).keys().await?;
        assert!(kings.iter().any(|key| names[key] == "The Lion King"), "a whole word at the end of a title ranks above a longer word");
        for term in [
            "lord rings", "fellowship ring", "lord of the ring", "return of the king", "return king", "dark knight", "the dark knight rises",
            "empire strikes back", "star wars empire", "harry potter stone", "harry potter and the chamber", "harry poter azkaban",
            "matrix revolution", "the matrix", "pirates caribbean pearl", "pirates of the caribbean dead man", "back to the future 2",
            "lord of the rings return of the king batman", "king", "the ring",
        ] {
            let keys = Item::search(term).limit(4).keys().await?;
            let found: Vec<&str> = keys.iter().map(|key| names[key]).collect();
            println!("{term:<44} → {}", found.join(" | "));
        }
        Ok(())
    })
    .await
}

/// The played and favorite flags reach the search document: a filter follows each write to the user's row.
#[laravel::test(app = embedded_app)]
async fn embedded_user_flags(app: Application) -> laravel::Result<()> {
    app.scope(|| async {
        let user = User::factory().create().await?;
        create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
        create!(Item { id: uid(201), library_id: uid(1), kind: "Movie", name: "First", sort_name: larafin_db::SortRules::default().key("First"), year: 1999 }).await?;
        create!(Item { id: uid(202), library_id: uid(1), kind: "Movie", name: "Second", sort_name: larafin_db::SortRules::default().key("Second"), year: 2003 }).await?;
        create!(UserItem { user_id: user.id, item_id: uid(201), played: true, is_favorite: true, .. }).await?;
        let found = |field: &str| Item::search("").filter(db::col(field).is_in(vec![user.id])).keys();
        assert_eq!(found("played_by").await?, [uid(201)]);
        assert_eq!(found("favorite_of").await?, [uid(201)]);
        let mut row = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(uid(201))).await?.expect("the user's row");
        update!(row { played: false }).await?;
        assert!(found("played_by").await?.is_empty());
        Ok(())
    })
    .await
}

/// `order_by` a year sorts the films by it, the newest first.
#[laravel::test(app = embedded_app)]
async fn embedded_orders_by_year(app: Application) -> laravel::Result<()> {
    app.scope(|| async {
        create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
        for (n, name, year) in [(301, "Old", 1999), (302, "New", 2015), (303, "Mid", 2003)] {
            create!(Item { id: uid(n), library_id: uid(1), kind: "Movie", name: name, sort_name: larafin_db::SortRules::default().key(name), year: year }).await?;
        }
        let keys = Item::search("").order_by(Item::year.desc()).keys().await?;
        assert_eq!(keys, [uid(302), uid(303), uid(301)]);
        Ok(())
    })
    .await
}

/// A series of five episodes, and a user who has seen none of them.
async fn series() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    create!(Library { id: uid(1), name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let show = create!(Item { id: uid(600), library_id: uid(1), kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    for number in 1..=5 {
        create!(Item { id: uid(610 + number as u128), library_id: uid(1), parent_id: show.id, series_id: show.id, kind: "Episode", name: format!("Episode {number}"), sort_name: format!("Episode {number:02}"), index_number: Some(number), parent_index_number: Some(1) }).await?;
    }
    Ok(user)
}

/// Marking a series played in one request writes its episodes in that request; the next request's listing shows all five.
#[laravel::test(app = embedded_app)]
async fn embedded_request_writes_show_in_the_next_request(app: Application) -> laravel::Result<()> {
    let user = app.scope(series).await?;
    let token = token(&app, &user).await;
    let played = "/Items?Recursive=true&IncludeItemTypes=Episode&Filters=IsPlayed";
    assert_eq!(ordered(&app, &token, played).await.0, 0);
    app.post(format!("/UserPlayedItems/{}", id(600))).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok();
    let (total, ids) = ordered(&app, &token, played).await;
    assert_eq!((total, ids.len()), (5, 5));
    Ok(())
}

/// A search inside a request reads the writes the request has not committed yet.
#[laravel::test(app = embedded_app)]
async fn embedded_deferred_writes_are_searchable(app: Application) -> laravel::Result<()> {
    app.scope(|| async {
        create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
        larafin_search_index::deferring(async {
            create!(Item { id: uid(202), library_id: uid(1), kind: "Movie", name: "Deferred", sort_name: larafin_db::SortRules::default().key("Deferred"), year: 2001 }).await?;
            assert_eq!(Item::search("deferred").keys().await?, [uid(202)]);
            Ok(())
        })
        .await
    })
    .await
}

/// The server and its worker are two processes on one folder: both write to it, and each finds what the other wrote,
/// deleted or built again.
#[laravel::test(app = embedded_app)]
async fn embedded_index_is_shared_between_processes(app: Application) -> laravel::Result<()> {
    let folder = app.scope(|| async { laravel::config().section::<larafin_search_index::EmbeddedSearch>().path.clone() }).await;
    let worker = app_with("embedded", vec![("SEARCH_EMBEDDED_PATH", folder)]);
    let add = async |n: u128, name: &'static str| create!(Item { id: uid(n), library_id: uid(1), kind: "Movie", name: name, sort_name: larafin_db::SortRules::default().key(name) }).await.map(|_| ());
    let found = async || Item::search("").order_by(Item::sort_name.asc()).keys().await;
    for app in [&app, &worker] {
        app.scope(async || create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await).await?;
    }
    app.scope(async || add(501, "Alpha").await).await?;
    worker.scope(async || add(502, "Bravo").await).await?;
    assert_eq!(app.scope(found).await?, [uid(501), uid(502)]);
    app.scope(async || add(503, "Charlie").await).await?;
    assert_eq!(worker.scope(found).await?, [uid(501), uid(502), uid(503)]);
    // Many at once from both: each waits for its turn.
    let many = async |app: &Application, first: u128| {
        for n in first..first + 10 {
            app.scope(async || add(n, "Delta").await).await?;
        }
        Ok::<(), laravel::Error>(())
    };
    let (one, other) = tokio::join!(many(&app, 600), many(&worker, 700));
    one?;
    other?;
    assert_eq!((app.scope(found).await?.len(), worker.scope(found).await?.len()), (23, 23));
    worker.scope(async || {
        create!(Item { id: uid(501), library_id: uid(1), kind: "Movie", name: "Alpha", sort_name: larafin_db::SortRules::default().key("Alpha") }).await?.delete().await
    }).await?;
    assert_eq!(app.scope(found).await?.len(), 22);
    Ok(())
}

/// `order_by` a name sorts across segments: each create is its own commit, so the names of two segments interleave,
/// one name is in both, and an item with no name sorts first.
#[laravel::test(app = embedded_app)]
async fn embedded_orders_by_name_across_segments(app: Application) -> laravel::Result<()> {
    app.scope(|| async {
        create!(Library { id: uid(1), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
        for (n, name) in [(401, "Delta"), (402, "Bravo"), (403, "Echo")] {
            create!(Item { id: uid(n), library_id: uid(1), kind: "Movie", name: name, sort_name: larafin_db::SortRules::default().key(name) }).await?;
        }
        for (n, name) in [(404, "Charlie"), (405, "Bravo"), (406, "Alpha"), (407, "")] {
            create!(Item { id: uid(n), library_id: uid(1), kind: "Movie", name: name, sort_name: larafin_db::SortRules::default().key(name) }).await?;
        }
        let asc = Item::search("").order_by(Item::sort_name.asc()).keys().await?;
        assert_eq!(asc, [uid(407), uid(406), uid(402), uid(405), uid(404), uid(401), uid(403)]);
        let desc = Item::search("").order_by(Item::sort_name.desc()).keys().await?;
        assert_eq!(desc, [uid(403), uid(401), uid(404), uid(402), uid(405), uid(406), uid(407)]);
        Ok(())
    })
    .await
}

/// A timestamp `day` days after 2023-11-14, so the episodes and extras have distinct `created_at`.
fn stamp(day: i64) -> laravel::Result<laravel::time::Timestamp> {
    Ok(laravel::time::Timestamp::from_second(1_700_000_000 + day * 86_400)?)
}

/// A show of two seasons and a specials season, with a special and two future premieres; a film with three extras.
async fn shows_and_extras() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    create!(Library { id: uid(3), name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    create!(Library { id: uid(4), name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let show = create!(Item { id: uid(600), library_id: uid(3), kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    create!(Item { id: uid(601), library_id: uid(3), parent_id: show.id, series_id: show.id, kind: "Season", name: "Season 1", sort_name: "Season 01", index_number: Some(1) }).await?;
    create!(Item { id: uid(602), library_id: uid(3), parent_id: show.id, series_id: show.id, kind: "Season", name: "Season 2", sort_name: "Season 02", index_number: Some(2) }).await?;
    create!(Item { id: uid(603), library_id: uid(3), parent_id: show.id, series_id: show.id, kind: "Season", name: "Specials", sort_name: "Specials" }).await?;
    let today = laravel::time::today();
    let (soon, later) = (today.checked_add(3.days())?, today.checked_add(10.days())?);
    create!(Item { id: uid(611), library_id: uid(3), parent_id: uid(601), series_id: show.id, kind: "Episode", name: "Pilot", sort_name: "Episode 01", index_number: Some(1), parent_index_number: Some(1), listing_position: Some(1), aired_position: Some(1), created_at: stamp(3)? }).await?;
    create!(Item { id: uid(612), library_id: uid(3), parent_id: uid(601), series_id: show.id, kind: "Episode", name: "Second", sort_name: "Episode 02", index_number: Some(2), parent_index_number: Some(1), listing_position: Some(2), aired_position: Some(2), created_at: stamp(1)? }).await?;
    create!(Item { id: uid(613), library_id: uid(3), parent_id: uid(602), series_id: show.id, kind: "Episode", name: "Third", sort_name: "Episode 03", index_number: Some(1), parent_index_number: Some(2), listing_position: Some(3), aired_position: Some(3), premiere_date: Some(soon), created_at: stamp(2)? }).await?;
    create!(Item { id: uid(614), library_id: uid(3), parent_id: uid(602), series_id: show.id, kind: "Episode", name: "Fourth", sort_name: "Episode 04", index_number: Some(2), parent_index_number: Some(2), aired_position: Some(4), created_at: stamp(5)? }).await?;
    create!(Item { id: uid(615), library_id: uid(3), parent_id: uid(603), series_id: show.id, kind: "Episode", name: "Special", sort_name: "Episode 05", index_number: Some(1), parent_index_number: Some(0), airs_before_season: Some(2), listing_position: Some(4), created_at: stamp(4)? }).await?;
    create!(Item { id: uid(616), library_id: uid(3), parent_id: uid(602), series_id: show.id, kind: "Episode", name: "Fifth", sort_name: "Episode 06", index_number: Some(3), parent_index_number: Some(2), listing_position: Some(5), aired_position: Some(5), premiere_date: Some(later), created_at: stamp(6)? }).await?;
    create!(Item { id: uid(620), library_id: uid(4), kind: "Movie", name: "Alien", sort_name: larafin_db::SortRules::default().key("Alien"), year: 1979, created_at: stamp(0)? }).await?;
    create!(Item { id: uid(621), library_id: uid(4), owner_id: uid(620), extra_type: "Featurette".to_owned(), kind: "Video", name: "Making of", sort_name: "making of", created_at: stamp(7)? }).await?;
    create!(Item { id: uid(622), library_id: uid(4), owner_id: uid(620), extra_type: "ThemeSong".to_owned(), kind: "Audio", name: "Main Theme", sort_name: "main theme", created_at: stamp(8)? }).await?;
    create!(Item { id: uid(623), library_id: uid(4), owner_id: uid(620), extra_type: "Trailer".to_owned(), kind: "Trailer", name: "Teaser", sort_name: "teaser", created_at: stamp(9)? }).await?;
    Ok(user)
}

/// The ids a response lists: its array, or its `Items` when it is a page.
async fn listed(app: &Application, token: &str, path: &str) -> Vec<String> {
    let body = app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
    let rows = body.as_array().or(body["Items"].as_array()).cloned().unwrap_or_default();
    rows.iter().filter_map(|row| row["Id"].as_str().map(str::to_owned)).collect()
}

/// Both apps list the same ids for `path`, the order included, and the list is not empty.
async fn same_list(app: &Application, sql: &Application, tokens: &Tokens, path: &str) {
    let (embedded, truth) = (listed(app, &tokens.0, path).await, listed(sql, &tokens.1, path).await);
    assert_eq!(embedded, truth, "{path}");
    assert!(!embedded.is_empty(), "{path}");
}

/// The routes the embedded engine serves from its index answer as SQL does: shows, upcoming, latest and extras.
#[laravel::test(app = embedded_app)]
async fn embedded_routes_match_sql(app: Application) -> laravel::Result<()> {
    let sql = sql_app();
    let outcome: laravel::Result<()> = async {
        let (user, sql_user) = (app.scope(shows_and_extras).await?, sql.scope(shows_and_extras).await?);
        let tokens = (token(&app, &user).await, token(&sql, &sql_user).await);
        app.command("search:index Item").await.assert_successful();
        app.command("search:import Item").await.assert_successful();
        let (show, film, season) = (id(600), id(620), id(602));
        for path in [
            format!("/Shows/{show}/Seasons"),
            format!("/Shows/{show}/Episodes"),
            format!("/Shows/{show}/Episodes?season=1"),
            format!("/Shows/{show}/Episodes?seasonId={season}"),
            "/Shows/Upcoming".to_owned(),
            format!("/Items/Latest?ParentId={}&GroupItems=false", id(3)),
            format!("/Items/Latest?ParentId={}&GroupItems=false", id(4)),
            format!("/Items/{film}/SpecialFeatures"),
            format!("/Items/{film}/LocalTrailers"),
            format!("/Items/{film}/ThemeSongs"),
        ] {
            same_list(&app, &sql, &tokens, &path).await;
        }
        Ok(())
    }
    .await;
    app.command("search:delete-index Item").await.assert_successful();
    outcome
}
