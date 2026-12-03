use laravel::config::database::{ConnectionConfig, Database, Source};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel"),
        )
        .apply_env(env);

    if let Some(url) = env.get::<String>("JELLYFIN_DATABASE_URL").filter(|url| !url.is_empty()) {
        database.add_connection("jellyfin", ConnectionConfig::new(url));
    }

    // In WAL, NORMAL skips the fsync of each commit: commits survive an app crash, only a power loss may drop the last ones.
    let sqlite: Vec<String> = database.connections.iter().filter(|(_, c)| matches!(&c.source, Source::Url(url) if url.starts_with("sqlite:"))).map(|(name, _)| name.clone()).collect();
    for name in sqlite {
        if let Some(connection) = database.connections.remove(&name) {
            database.connections.insert(name, connection.initialize("PRAGMA journal_mode = WAL").initialize("PRAGMA synchronous = NORMAL"));
        }
    }

    database
}
