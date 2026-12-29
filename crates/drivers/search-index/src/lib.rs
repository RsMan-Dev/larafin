//! The `embedded` search engine: one tantivy index per search index, in a folder, with no server. The processes of an installation
//! (the server, its worker, a command) share the folder: each writes in its turn, and reads what the others wrote.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use laravel::search::{Document, Engine, Hits, Index, Ranking, Search};
use serde_json::Value as Json;
use tantivy::Term;

use crate::query::search_shard;
use crate::schema::{KEY, document, key_text};
use crate::shard::{Change, Shard, commit, turn, write};

mod facets;
mod fuzzy;
mod provider;
mod query;
mod ranking;
mod schema;
mod shard;
mod text;

pub use provider::{EmbeddedSearch, SearchIndexServiceProvider};
pub use text::{remove_diacritics, search_key};

tokio::task_local! {
    /// Set while an HTTP request runs: its writes stay pending until `commit_all` ends the request.
    static DEFERRED: ();
}

/// Every engine's state, held weakly: each app has its own engine, and a request's commit reaches all of them. It stays a
/// `static`: `commit_all` runs on a task `tokio::spawn` starts, outside the application's context, and `Embedded::new` takes
/// no handle on a service. Passing one (`Arc` to both sides) is the way out; it is not done here.
static STATES: Mutex<Vec<Weak<State>>> = Mutex::new(Vec::new());

/// The engine's state: the folder of the indexes, and each open index with its reader.
struct State {
    root: PathBuf,
    shards: Mutex<HashMap<String, Arc<Shard>>>,
}

#[derive(Clone)]
pub struct Embedded(Arc<State>);

impl Embedded {
    /// The engine over the folder `root`, where each index is a subfolder: registered so that a request's commit reaches it.
    pub fn new(root: PathBuf) -> laravel::Result<Self> {
        let state = Arc::new(State { root, shards: Mutex::new(HashMap::new()) });
        let mut states = STATES.lock().map_err(|_| laravel::Error::msg("the embedded search states are poisoned"))?;
        states.retain(|state| state.strong_count() > 0);
        states.push(Arc::downgrade(&state));
        Ok(Embedded(state))
    }

    /// Run `work` on a blocking thread, with the shard of `index` when it exists or `create` makes it.
    async fn run<T: Send + 'static>(&self, index: &Index, create: bool, work: impl FnOnce(Option<Arc<Shard>>, &Index) -> laravel::Result<T> + Send + 'static) -> laravel::Result<T> {
        let (engine, index) = (self.clone(), index.clone());
        tokio::task::spawn_blocking(move || {
            let shard = engine.shard(&index, create)?;
            work(shard, &index)
        })
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?
    }
}

/// Runs `future` as an HTTP request: its search writes wait for `commit_all`, one commit at the request's end.
pub async fn deferring<F: std::future::Future>(future: F) -> F::Output {
    DEFERRED.scope((), future).await
}

/// Commits the writes that requests deferred, on a blocking thread; a failure is logged and the next search retries it.
pub async fn commit_all() {
    let states: Vec<Arc<State>> = STATES.lock().map(|states| states.iter().filter_map(Weak::upgrade).collect()).unwrap_or_default();
    let shards: Vec<Arc<Shard>> = states
        .iter()
        .filter_map(|state| state.shards.lock().ok())
        .flat_map(|shards| shards.values().filter(|shard| shard.pending.try_lock().map_or(true, |pending| !pending.is_empty())).cloned().collect::<Vec<_>>())
        .collect();
    if shards.is_empty() {
        return;
    }
    let done = tokio::task::spawn_blocking(move || {
        for shard in shards {
            if let Err(error) = commit(&shard) {
                tracing::error!(%error, "the embedded search could not commit a request's changes");
            }
        }
    })
    .await;
    if let Err(error) = done {
        tracing::error!(%error, "the embedded search commit stopped");
    }
}

impl Engine for Embedded {
    fn supports_expressions(&self) -> bool {
        true
    }

    async fn upsert(&self, index: &Index, documents: &[Document]) -> laravel::Result<()> {
        let documents = documents.to_vec();
        // Read here: the blocking thread that runs the write has no task-local of the request.
        let defer = DEFERRED.try_with(|_| ()).is_ok();
        self.run(index, true, move |shard, index| {
            let shard = shard.ok_or_else(|| laravel::Error::msg("the index was not created"))?;
            let schema = shard.index.schema();
            let key = schema.get_field(KEY)?;
            let rows = documents.iter().map(|source| document(index, &schema, source)).collect::<laravel::Result<Vec<_>>>()?;
            write(&shard, defer, documents.iter().zip(rows).map(|(source, row)| Change::Put(Term::from_field_text(key, &key_text(&source.key)), row)))
        })
        .await
    }

    async fn delete(&self, index: &Index, keys: &[Json]) -> laravel::Result<()> {
        let keys: Vec<String> = keys.iter().map(key_text).collect();
        let defer = DEFERRED.try_with(|_| ()).is_ok();
        self.run(index, false, move |shard, _| {
            let Some(shard) = shard else { return Ok(()) };
            let key = shard.index.schema().get_field(KEY)?;
            write(&shard, defer, keys.iter().map(|text| Change::Delete(Term::from_field_text(key, text))))
        })
        .await
    }

    async fn search(&self, index: &Index, search: &Search) -> laravel::Result<Hits> {
        if !matches!(search.ranking, Ranking::Text) {
            return Err(laravel::Error::msg("the embedded engine searches text only: a semantic or hybrid search needs a meilisearch or typesense engine"));
        }
        let search = search.clone();
        self.run(index, false, move |shard, index| search_shard(shard, index, &search)).await
    }

    async fn flush(&self, index: &Index) -> laravel::Result<()> {
        self.run(index, false, move |shard, _| {
            let Some(shard) = shard else { return Ok(()) };
            write(&shard, false, [Change::Clear])
        })
        .await
    }

    async fn sync_index(&self, index: &Index) -> laravel::Result<()> {
        self.run(index, true, |_, _| Ok(())).await
    }

    async fn delete_index(&self, name: &str) -> laravel::Result<bool> {
        let mut shards = self.0.shards.lock().map_err(|_| laravel::Error::msg("the embedded search lock is poisoned"))?;
        shards.remove(name);
        let dir = self.0.root.join(name);
        let _turn = turn(&dir)?;
        let existed = dir.exists();
        if existed {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::search::Kind;

    /// A folder under the temporary directory, removed when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("larafin-search-index-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn index(name: &str) -> Index {
        Index { name: name.to_owned(), model: "Item", key: "id", key_kind: Kind::Id, fields: &[], dimensions: None }
    }

    #[test]
    fn a_new_engine_creates_no_folder() -> laravel::Result<()> {
        let scratch = Scratch::new("new");
        Embedded::new(scratch.0.clone())?;
        assert!(!scratch.0.exists());
        Ok(())
    }

    #[tokio::test]
    async fn syncing_an_index_twice_keeps_it() -> laravel::Result<()> {
        let scratch = Scratch::new("sync");
        let engine = Embedded::new(scratch.0.clone())?;
        engine.sync_index(&index("items")).await?;
        engine.sync_index(&index("items")).await?;
        assert!(scratch.0.join("items").join("meta.json").exists());
        Ok(())
    }

    #[tokio::test]
    async fn deleting_an_index_reports_it_once() -> laravel::Result<()> {
        let scratch = Scratch::new("delete");
        let engine = Embedded::new(scratch.0.clone())?;
        engine.sync_index(&index("items")).await?;
        assert!(engine.delete_index("items").await?);
        assert!(!engine.delete_index("items").await?);
        Ok(())
    }

    #[tokio::test]
    async fn deleting_a_missing_index_removes_nothing() -> laravel::Result<()> {
        let scratch = Scratch::new("missing");
        let engine = Embedded::new(scratch.0.clone())?;
        engine.delete(&index("items"), &[Json::from("1")]).await?;
        assert!(!scratch.0.exists());
        Ok(())
    }

    #[tokio::test]
    async fn deleting_an_absent_key_is_not_an_error() -> laravel::Result<()> {
        let scratch = Scratch::new("absent");
        let engine = Embedded::new(scratch.0.clone())?;
        engine.sync_index(&index("items")).await?;
        engine.delete(&index("items"), &[Json::from("1")]).await?;
        Ok(())
    }

    #[tokio::test]
    async fn flushing_a_missing_index_is_not_an_error() -> laravel::Result<()> {
        let scratch = Scratch::new("flush");
        let engine = Embedded::new(scratch.0.clone())?;
        engine.flush(&index("items")).await?;
        assert!(!scratch.0.exists());
        Ok(())
    }

    #[tokio::test]
    async fn deferring_returns_what_its_future_returns() {
        assert_eq!(deferring(async { 7 }).await, 7);
    }

    #[tokio::test]
    async fn committing_with_nothing_pending_writes_nothing() -> laravel::Result<()> {
        let scratch = Scratch::new("commit");
        Embedded::new(scratch.0.clone())?;
        commit_all().await;
        assert!(!scratch.0.exists());
        Ok(())
    }
}
