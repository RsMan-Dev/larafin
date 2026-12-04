//! Real-time monitoring of the library folders (Jellyfin's `EnableRealtimeMonitor`): a change queues one scan,
//! once the folders have been quiet for `SETTLE`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use laravel::str::Uuid;
use notify::event::{AccessKind, AccessMode, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::jobs::ScanLibrary;
use crate::models::{Library, disk_file};

/// Jellyfin waits this long after the last change before it scans.
pub const SETTLE: Duration = Duration::from_secs(60);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Libraries with changes not yet scanned, by the time of their last change.
#[derive(Default)]
pub struct Pending {
    last: HashMap<Uuid, Instant>,
}

impl Pending {
    pub fn touch(&mut self, library: Uuid, now: Instant) {
        self.last.insert(library, now);
    }

    /// The libraries quiet for `SETTLE`; each is returned once per burst of changes.
    pub fn due(&mut self, now: Instant) -> Vec<Uuid> {
        let mut due = Vec::new();
        self.last.retain(|id, last| {
            let quiet = now.duration_since(*last) >= SETTLE;
            if quiet {
                due.push(*id);
            }
            !quiet
        });
        due
    }
}

/// Watched roots and watcher of each library, replaced when its folders or option change.
type Watches = HashMap<Uuid, (Vec<PathBuf>, RecommendedWatcher)>;

fn enabled(library: &Library) -> bool {
    library.options.as_ref().and_then(|o| o["EnableRealtimeMonitor"].as_bool()).unwrap_or(true)
}

/// Creations, removals, renames and finished writes, outside hidden entries and partial downloads.
fn wanted(event: &Event, roots: &[PathBuf]) -> bool {
    let kind = matches!(event.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) | EventKind::Access(AccessKind::Close(AccessMode::Write)));
    kind && event.paths.iter().any(|p| {
        let rel = roots.iter().find_map(|r| p.strip_prefix(r).ok()).unwrap_or(p);
        let hidden = rel.components().any(|c| c.as_os_str().to_str().is_some_and(|s| s.starts_with('.')));
        let partial = p.extension().is_some_and(|e| matches!(e.to_str(), Some("part" | "tmp" | "!qB")));
        !hidden && !partial
    })
}

fn watch(id: Uuid, roots: &[PathBuf], tx: UnboundedSender<Uuid>) -> notify::Result<RecommendedWatcher> {
    let filter = roots.to_vec();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| match event {
        Ok(event) if wanted(&event, &filter) => {
            let _ = tx.send(id);
        }
        Err(error) => tracing::warn!(%error, "library watch failed"),
        _ => {}
    })?;
    for root in roots {
        if let Err(error) = watcher.watch(root, RecursiveMode::Recursive) {
            tracing::warn!(path = %root.display(), %error, "library folder not watched");
        }
    }
    Ok(watcher)
}

/// Makes the watchers match the libraries: added, removed, disabled or moved folders.
async fn reconcile(watches: &mut Watches, tx: &UnboundedSender<Uuid>) -> laravel::Result<()> {
    let libraries = Library::query().get().await?;
    let base = disk_file("media", "")?;
    watches.retain(|id, _| libraries.iter().any(|l| l.id == *id && enabled(l)));
    for library in libraries.iter().filter(|l| enabled(l)) {
        let roots: Vec<PathBuf> = library.paths.iter().map(|p| base.join(p)).collect();
        if watches.get(&library.id).is_some_and(|(r, _)| *r == roots) {
            continue;
        }
        match watch(library.id, &roots, tx.clone()) {
            Ok(watcher) => {
                watches.insert(library.id, (roots, watcher));
            }
            Err(error) => tracing::warn!(library = %library.name, %error, "library not watched"),
        }
    }
    Ok(())
}

/// The first tick of the server starts the monitor; later ticks do nothing.
pub async fn start() -> laravel::Result<()> {
    std::sync::LazyLock::force(&crate::jellyfin::api::dashboard::BOOTED);
    if STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    laravel::task::spawn(async move {
        let mut watches = Watches::new();
        let mut pending = Pending::default();
        let mut settle = tokio::time::interval(Duration::from_secs(1));
        let mut reload = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                Some(id) = rx.recv() => pending.touch(id, Instant::now()),
                _ = settle.tick() => {
                    for library_id in pending.due(Instant::now()) {
                        if let Err(error) = (ScanLibrary { library_id }).dispatch().await {
                            tracing::error!(%error, "realtime scan not queued");
                        }
                    }
                }
                _ = reload.tick() => {
                    if let Err(error) = reconcile(&mut watches, &tx).await {
                        tracing::error!(%error, "library watchers not reloaded");
                    }
                }
            }
        }
    });
    Ok(())
}
