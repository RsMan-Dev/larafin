use laravel::config::database::{ConnectionConfig, Database, Source};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://localhost/larafin"),
        )
        .apply_env(env);

    if let Some(url) = env.get::<String>("JELLYFIN_DATABASE_URL").filter(|url| !url.is_empty()) {
        database.add_connection("jellyfin", ConnectionConfig::new(url));
    }

    // A read-only database (Jellyfin's, for the import) refuses these writes, so it's left as it is.
    // In WAL, NORMAL skips the fsync of each commit: commits survive an app crash, only a power loss may drop the last ones.
    let sqlite: Vec<String> = database.connections.iter().filter(|(_, c)| matches!(&c.source, Source::Url(url) if url.starts_with("sqlite:") && !url.contains("mode=ro"))).map(|(name, _)| name.clone()).collect();
    for name in sqlite {
        if let Some(connection) = database.connections.remove(&name) {
            // Without statistics on new indexes the planner picked (kind, premiere_date) and sorted every movie (6400 to 4100 req/s);
            // the optimize SQLite advises at open analyzes only tables whose statistics are missing or stale. No analysis_limit:
            // sampled statistics counted 401 primary items out of 7548 and slowed search and Latest four times.
            // A write waits 30 s for its turn, not SQLite's usual 5: with the disk busy (a file of 8 GB written beside it) one commit
            // held the others for 5.7 s, and the reports of a playback were refused.
            let connection = connection.initialize("PRAGMA busy_timeout = 30000").initialize("PRAGMA journal_mode = WAL").initialize("PRAGMA synchronous = NORMAL");
            database.connections.insert(name, connection.initialize("PRAGMA optimize = 0x10002"));
        }
    }

    database
}

#[cfg(test)]
mod tests {
    use super::database;
    use crate::env_of;
    use laravel::config::database::Source;

    #[test]
    fn the_postgres_connection_is_always_there() {
        assert!(database(&env_of(&[])).connections.contains_key("postgres"));
    }

    #[test]
    fn the_jellyfin_connection_is_added_when_its_url_is_set() {
        let url = "sqlite://jellyfin-under-test.db?mode=ro";
        let database = database(&env_of(&[("JELLYFIN_DATABASE_URL", url)]));
        assert!(matches!(&database.connections["jellyfin"].source, Source::Url(found) if found == url));
    }

    #[test]
    fn an_empty_jellyfin_url_adds_no_connection() {
        assert!(!database(&env_of(&[("JELLYFIN_DATABASE_URL", "")])).connections.contains_key("jellyfin"));
    }
}
