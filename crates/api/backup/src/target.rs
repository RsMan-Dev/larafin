//! Where the database is: the archive copies it from there, the restore puts it back.

use std::path::PathBuf;

use laravel::config::database::{Database, Source};
use laravel::prelude::*;

pub enum Target {
    Sqlite(PathBuf),
    Postgres(String),
}

pub(crate) fn target() -> laravel::Result<Target> {
    let config = laravel::config();
    let database = config.section::<Database>();
    match &database.connections.get(&database.default).or_abort(500)?.source {
        Source::Url(url) if url.starts_with("postgres") => Ok(Target::Postgres(url.clone())),
        Source::Url(url) => Ok(Target::Sqlite(url.trim_start_matches("sqlite:").trim_start_matches("//").split('?').next().unwrap_or_default().into())),
        #[allow(unreachable_patterns)]
        Source::Sqlite(options) => Ok(Target::Sqlite(options.filename.clone())),
        #[allow(unreachable_patterns)]
        _ => Err(laravel::abort(500)),
    }
}
