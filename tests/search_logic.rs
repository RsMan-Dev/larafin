//! `|`, `&` and `!` over filterable fields on the real search servers, which must return the rows
//! SQL returns. Set `SEARCH_LOGIC_LIVE=1` with `MEILISEARCH_HOST` or `TYPESENSE_HOST` (and
//! `TYPESENSE_API_KEY`) to run them.

use std::time::Duration;

use laravel::db;
use laravel::model::model;
use laravel::search::{self, Searchable};
use laravel::testing::prelude::*;

#[model(searchable(document = ProbeDocument))]
pub struct Probe {
    pub id: i64,
    pub title: String,
    pub a: Option<i64>,
    pub b: i64,
    pub tags: String,
}

#[derive(search::Document)]
pub struct ProbeDocument {
    #[search]
    title: String,
    #[search(filterable)]
    a: Option<i64>,
    #[search(filterable)]
    b: i64,
    #[search(filterable)]
    tags: Vec<i64>,
}

impl From<&Probe> for ProbeDocument {
    fn from(probe: &Probe) -> Self {
        Self {
            title: probe.title.clone(),
            a: probe.a,
            b: probe.b,
            tags: tags(&probe.tags),
        }
    }
}

impl Searchable for Probe {}

fn tags(text: &str) -> Vec<i64> {
    text.split(',').filter_map(|tag| tag.parse().ok()).collect()
}

/// Each row's id, `a`, `b`, and comma-separated tags: an empty `tags` is an empty array.
const ROWS: [(i64, Option<i64>, i64, &str); 6] = [
    (1, Some(1), 1, "1,2"),
    (2, Some(2), 2, "2"),
    (3, Some(3), 3, "3"),
    (4, Some(3), 1, ""),
    (5, Some(1), 4, "4,5"),
    (6, Some(2), 5, ""),
];

fn configure(engine: &str, host: String) -> Application {
        let file = std::env::temp_dir().join(format!("search-logic-{engine}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let url = format!("sqlite://{}?mode=rwc", file.display());
        let host_key = if engine == "meilisearch" { "MEILISEARCH_HOST" } else { "TYPESENSE_HOST" };
        let mut envs = vec![
            ("APP_ENV", "testing".to_owned()),
            ("DATABASE_URL", url),
            ("CACHE_STORE", "memory".to_owned()),
            ("QUEUE_CONNECTION", "sync".to_owned()),
            ("SESSION_DRIVER", "memory".to_owned()),
            ("BCRYPT_ROUNDS", "4".to_owned()),
            ("BROADCAST_CONNECTION", "discard".to_owned()),
            ("SEARCH_ENGINE", engine.to_owned()),
            ("SEARCH_PREFIX", format!("probe_{engine}_{}_", std::process::id())),
            (host_key, host),
        ];
        if engine == "typesense" {
            envs.push(("TYPESENSE_API_KEY", std::env::var("TYPESENSE_API_KEY").unwrap_or_default()));
        }
        app::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_envs(envs)
            .create()
}

fn meili_app() -> Application {
    configure("meilisearch", std::env::var("MEILISEARCH_HOST").unwrap_or_default())
}

fn typesense_app() -> Application {
    configure("typesense", std::env::var("TYPESENSE_HOST").unwrap_or_default())
}

async fn sql(condition: db::Condition) -> laravel::Result<Vec<i64>> {
    let mut keys = Probe::query().filter(condition).pluck(Probe::id).await?;
    keys.sort_unstable();
    Ok(keys)
}

async fn engine_keys(condition: db::Condition) -> laravel::Result<Vec<i64>> {
    let mut keys = Probe::search("item").filter(condition).keys().await?;
    keys.sort_unstable();
    Ok(keys)
}

async fn exercise(app: &Application) -> laravel::Result<()> {
    let connection = db::default_connection()?;
    connection
        .query("CREATE TABLE probes (id INTEGER PRIMARY KEY, title TEXT NOT NULL, a INTEGER, b INTEGER NOT NULL, tags TEXT NOT NULL)")
        .statement()
        .await?;
    for (id, a, b, tags) in ROWS {
        let a = a.map_or("NULL".to_owned(), |a| a.to_string());
        connection
            .query(db::AssertSqlSafe(format!("INSERT INTO probes (id, title, a, b, tags) VALUES ({id}, 'item {id}', {a}, {b}, '{tags}')")))
            .statement()
            .await?;
    }
    app.command("search:index Probe").await.assert_successful();
    app.command("search:import Probe").await.assert_successful();
    for _ in 0..300 {
        if engine_keys(Probe::b.ge(0)).await? == [1, 2, 3, 4, 5, 6] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let cases = [
        Probe::a.eq(1) | Probe::b.eq(2),
        !(Probe::a.eq(1) & Probe::b.eq(1)),
        !Probe::a.eq(1),
        !Probe::a.is_in([1, 2]),
        Probe::a.is_not_in([2]) & !Probe::b.eq(4),
        Probe::a.eq(1) | (Probe::b.eq(3) & Probe::a.ne(2)),
    ];
    for case in cases {
        assert_eq!(engine_keys(case.clone()).await?, sql(case).await?);
    }
    // Arrays have no SQL to compare with: an element must match, and an empty array matches only the negations.
    let arrays = [
        (db::col("tags").eq(2), vec![1, 2]),
        (db::col("tags").ne(2), vec![3, 4, 5, 6]),
        (db::col("tags").is_in([4, 5]), vec![5]),
        (db::col("tags").is_not_in([2]), vec![3, 4, 5, 6]),
        (db::col("tags").eq(2) | Probe::a.eq(1), vec![1, 2, 5]),
    ];
    for (case, expected) in arrays {
        assert_eq!(engine_keys(case).await?, expected);
    }
    Ok(())
}

async fn run(app: Application) -> laravel::Result<()> {
    if std::env::var("SEARCH_LOGIC_LIVE").is_err() {
        return Ok(());
    }
    let outcome = exercise(&app).await;
    app.command("search:delete-index Probe").await.assert_successful();
    outcome
}

#[laravel::test(app = meili_app)]
async fn meilisearch_matches_sql(app: Application) -> laravel::Result<()> {
    run(app).await
}

#[laravel::test(app = typesense_app)]
async fn typesense_matches_sql(app: Application) -> laravel::Result<()> {
    run(app).await
}
