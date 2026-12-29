//! Where the tests keep the databases and the search indexes they write: each write waits until the disk has it, which was
//! nearly all of their time (60 s against 1.6 s for one test on a busy disk). In memory there is nothing to wait for.

use std::path::PathBuf;
use std::sync::Once;
use std::time::Duration;

/// `/dev/shm`, the memory Linux offers as a folder, else the system's temporary folder.
pub fn memory_dir() -> PathBuf {
    static SWEPT: Once = Once::new();
    let shared = PathBuf::from("/dev/shm");
    let root = if shared.is_dir() { shared } else { std::env::temp_dir() }.join("larafin-tests");
    SWEPT.call_once(|| {
        std::fs::create_dir_all(&root).expect("the tests' folder is made");
        // What a former run left would keep its memory: no run lasts an hour.
        for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(3600));
            if old {
                let _ = std::fs::remove_dir_all(entry.path()).or_else(|_| std::fs::remove_file(entry.path()));
            }
        }
    });
    root
}
