//! Pipelining lanes: shared PostgreSQL connections for plain reads, enabled by `DB_PIPELINE_LANES`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::time::Instant;

use crate::Result;
use crate::config::database::{Host, Source};

use super::Entry;
use super::diagnostics::QueryInfo;
use super::driver::DriverOptions;
use super::driver::postgres::PgConn;

pub(crate) struct Lanes {
    slots: Box<[Mutex<Option<Arc<PgConn>>>]>,
    next: AtomicUsize,
    per_task: bool,
}

impl Lanes {
    pub(crate) fn from_env() -> Option<Self> {
        let count = std::env::var("DB_PIPELINE_LANES")
            .ok()?
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|count| *count > 0)?;
        Some(Self {
            slots: (0..count).map(|_| Mutex::new(None)).collect(),
            next: AtomicUsize::new(0),
            per_task: std::env::var("DB_PIPELINE_PER_TASK").is_ok_and(|value| value == "1"),
        })
    }

    /// The next lane in turn, with its connection reconnected when missing or closed. The lock is
    /// released while connecting, so two tasks may connect the same lane; the last one wins.
    pub(crate) async fn lane(&self, entry: &Entry, info: &QueryInfo) -> Result<(usize, Arc<PgConn>)> {
        // One lane per task, so the reads a request joins together pipeline on one socket.
        let turn = match tokio::task::try_id() {
            Some(id) if self.per_task => {
                let mut hasher = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(&id, &mut hasher);
                std::hash::Hasher::finish(&hasher) as usize
            }
            _ => self.next.fetch_add(1, Ordering::Relaxed),
        };
        let index = turn % self.slots.len();
        let current = self.slots[index].lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(conn) = current.filter(|conn| !conn.is_closed()) {
            return Ok((index, conn));
        }
        let conn = Arc::new(connect(entry, info).await?);
        *self.slots[index].lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&conn));
        Ok((index, conn))
    }

    pub(crate) fn drop_lane(&self, index: usize) {
        *self.slots[index].lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Opens the connection the writer pool would open: its first write host, the same deadline and init SQL.
async fn connect(entry: &Entry, info: &QueryInfo) -> Result<PgConn> {
    let config = &entry.config;
    let (source, host) = match config.write.as_ref().and_then(|write| write.hosts.first()) {
        Some(Host::Url(url)) => (Source::Url(url.clone()), None),
        Some(Host::Address(address)) => (config.source.clone(), Some(address.as_str())),
        None => (config.source.clone(), None),
    };
    let DriverOptions::Postgres(options) = DriverOptions::resolve(&source, &entry.base_path, host)? else {
        return Err(crate::error::fail(format!(
            "database endpoint for `{}` doesn't use PostgreSQL",
            entry.name
        )));
    };
    let deadline = Instant::now() + *config.acquire_timeout;
    let mut conn = PgConn::connect(&options, deadline)
        .await
        .map_err(|error| info.error(error))?;
    for statement in config.init_sql.iter() {
        conn.execute_simple(statement.as_str())
            .await
            .map_err(|error| info.error(error))?;
    }
    Ok(conn)
}
