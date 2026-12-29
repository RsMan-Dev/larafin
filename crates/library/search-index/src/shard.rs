//! The index on disk: its folder, the lock between processes, and the commits that write the pending changes.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use laravel::search::Index;
use tantivy::index::SegmentId;
use tantivy::{Index as Tantivy, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term};

use crate::Embedded;
use crate::ranking::Decoded;
use crate::schema::schema;
use crate::text::{ANALYZER, analyzer};

const WRITER_BYTES: usize = 50_000_000;

pub(crate) struct Shard {
    pub(crate) dir: PathBuf,
    pub(crate) index: Tantivy,
    pub(crate) reader: IndexReader,
    /// The index's description when the reader last read it: another process's commit changes it.
    pub(crate) seen: Mutex<Vec<u8>>,
    /// The changes to commit, kept here until they are: only one process at a time may hold tantivy's writer.
    pub(crate) pending: Mutex<Vec<Change>>,
    /// Each live segment's names and keys, decoded once: a segment never changes, and a lookup in its
    /// dictionary decompresses a whole block, where an array is read in nanoseconds.
    pub(crate) names: Mutex<HashMap<SegmentId, Decoded>>,
}

pub(crate) enum Change {
    /// The document of a key, in place of the one it had.
    Put(Term, TantivyDocument),
    Delete(Term),
    Clear,
}

impl Drop for Shard {
    fn drop(&mut self) {
        if let Err(error) = commit(self) {
            tracing::error!(%error, "the embedded search could not commit its last changes");
        }
    }
}

impl Embedded {
    pub(crate) fn shard(&self, index: &Index, create: bool) -> laravel::Result<Option<Arc<Shard>>> {
        let mut shards = self.0.shards.lock().map_err(|_| laravel::Error::msg("the embedded search lock is poisoned"))?;
        let dir = self.0.root.join(&index.name);
        let mut described = description(&dir)?;
        if let Some(shard) = shards.get(&index.name) {
            if described.as_ref().is_some_and(|now| shard.shows(now).unwrap_or(false)) {
                return Ok(Some(shard.clone()));
            }
            // Deleted or built again by another process, maybe with other fields.
            shards.remove(&index.name);
        }
        if described.is_none() {
            if !create {
                return Ok(None);
            }
            let _turn = turn(&dir)?;
            described = description(&dir)?;
            if described.is_none() {
                std::fs::create_dir_all(&dir)?;
                Tantivy::create_in_dir(&dir, schema(index))?;
                described = description(&dir)?;
            }
        }
        let built = Tantivy::open_in_dir(&dir)?;
        built.tokenizers().register(ANALYZER, analyzer());
        let reader = built.reader_builder().reload_policy(ReloadPolicy::Manual).try_into()?;
        let shard = Arc::new(Shard { dir, index: built, reader, seen: Mutex::new(described.unwrap_or_default()), pending: Mutex::default(), names: Mutex::default() });
        shards.insert(index.name.clone(), shard.clone());
        Ok(Some(shard))
    }
}

/// What tantivy tells of the index in `dir`, replaced whole at each commit; None when there is no index.
fn description(dir: &Path) -> laravel::Result<Option<Vec<u8>>> {
    match std::fs::read(dir.join("meta.json")) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Waits for the turn of this process to write the index in `dir`, which lasts until the file is dropped.
pub(crate) fn turn(dir: &Path) -> laravel::Result<std::fs::File> {
    if let Some(root) = dir.parent() {
        std::fs::create_dir_all(root)?;
    }
    let file = std::fs::File::options().create(true).append(true).open(dir.with_extension("lock"))?;
    file.lock()?;
    Ok(file)
}

impl Shard {
    /// Has the reader show the index described by `now`; false when it is another index, with other fields.
    fn shows(&self, now: &[u8]) -> laravel::Result<bool> {
        let mut seen = self.seen.lock().map_err(|_| laravel::Error::msg("the embedded search reader is poisoned"))?;
        if *seen != now {
            if self.index.load_metas()?.schema != self.index.schema() {
                return Ok(false);
            }
            self.reader.reload()?;
            *seen = now.to_vec();
        }
        Ok(true)
    }
}

/// Adds `changes` to the pending ones, and commits them now unless `defer` leaves them to `commit_all`.
pub(crate) fn write(shard: &Shard, defer: bool, changes: impl IntoIterator<Item = Change>) -> laravel::Result<()> {
    shard.pending.lock().map_err(|_| laravel::Error::msg("the embedded search changes are poisoned"))?.extend(changes);
    if defer { Ok(()) } else { commit(shard) }
}

/// Commits the pending changes and shows them to the searches before returning: the framework calls the engine once the
/// database transaction commits, so the index follows it at once. They stay pending when it fails, for the next commit.
pub(crate) fn commit(shard: &Shard) -> laravel::Result<()> {
    let mut pending = shard.pending.lock().map_err(|_| laravel::Error::msg("the embedded search changes are poisoned"))?;
    if pending.is_empty() {
        return Ok(());
    }
    let _turn = turn(&shard.dir)?;
    let mut writer: IndexWriter = shard.index.writer_with_num_threads(1, WRITER_BYTES)?;
    for change in pending.iter() {
        match change {
            Change::Put(key, document) => {
                writer.delete_term(key.clone());
                writer.add_document(document.clone())?;
            }
            Change::Delete(key) => {
                writer.delete_term(key.clone());
            }
            Change::Clear => {
                writer.delete_all_documents()?;
            }
        }
    }
    writer.commit()?;
    shard.reader.reload()?;
    pending.clear();
    drop(pending);
    // The segments this commit merges: a writer dropped before the end leaves them all apart.
    writer.wait_merging_threads()?;
    Ok(())
}
