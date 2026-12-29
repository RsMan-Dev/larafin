//! Real-time monitoring of the library folders (Jellyfin's `EnableRealtimeMonitor`): a change queues a `LibraryChanged`,
//! which debounces the scan.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::container::singleton;
use laravel::str::Uuid;
use notify::event::{AccessKind, AccessMode, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc::{self, UnboundedSender};

use larafin_db::{Library, disk_file};
use larafin_jobs::LibraryChanged;

mod provider;

pub use provider::MonitorServiceProvider;

/// Whether the monitor runs: the first tick starts it, later ticks do nothing.
struct Monitoring {
    started: AtomicBool,
}

#[singleton]
async fn monitoring() -> laravel::Result<Monitoring> {
    Ok(Monitoring { started: AtomicBool::new(false) })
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
    std::sync::LazyLock::force(&larafin_accounts::BOOTED);
    if laravel::resolve::<Monitoring>().await?.started.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    laravel::task::spawn(async move {
        let mut watches = Watches::new();
        let mut reload = tokio::time::interval(Duration::from_secs(60));
        let mut events = Vec::new();
        loop {
            tokio::select! {
                // A folder copied sends thousands of events: one dispatch per library for all those waiting.
                n = rx.recv_many(&mut events, 4096) => {
                    let libraries: std::collections::HashSet<Uuid> = events.drain(..n).collect();
                    for library_id in libraries {
                        if let Err(error) = (LibraryChanged { library_id }).dispatch().await {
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
