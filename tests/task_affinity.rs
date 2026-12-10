//! Reads that one task runs at the same time share one SQLite connection.

use std::path::PathBuf;

use laravel::testing::prelude::*;

fn db_file() -> PathBuf {
    std::env::temp_dir().join(format!("task-affinity-{}.sqlite", std::process::id()))
}

fn plain_app() -> Application {
    let file = db_file();
    let _ = std::fs::remove_file(&file);
    let url = format!("sqlite://{}?mode=rwc", file.display());
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("APP_ENV", "testing"), ("DATABASE_URL", url.as_str()), ("CACHE_STORE", "memory"), ("QUEUE_CONNECTION", "sync"), ("SESSION_DRIVER", "memory"), ("BCRYPT_ROUNDS", "4"), ("SEARCH_ENGINE", "database"), ("BROADCAST_CONNECTION", "discard")])
        .create()
}

/// A temp table lives on the one connection that created it, so four reads that all see it ran on that connection.
#[laravel::test(app = plain_app)]
async fn concurrent_reads_of_one_task_share_a_connection(_app: Application) -> laravel::Result<()> {
    let connection = laravel::db::default_connection()?;
    connection.query("CREATE TEMP TABLE affinity_probe (id INTEGER)").statement().await?;
    let reads = tokio::spawn(async move {
        assert!(tokio::task::try_id().is_some(), "the reads must run inside a tokio task");
        let probe = || connection.query("SELECT COUNT(*) AS n FROM temp.affinity_probe").select_one();
        tokio::try_join!(probe(), probe(), probe(), probe())
    });
    let (a, b, c, d) = reads.await.expect("the reads task")?;
    assert!(a.is_some() && b.is_some() && c.is_some() && d.is_some());
    let _ = std::fs::remove_file(db_file());
    Ok(())
}
