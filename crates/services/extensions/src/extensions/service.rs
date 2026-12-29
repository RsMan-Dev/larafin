//! The state the extensions share in this process: the merged settings, the tasks running, the watch of their folders, the
//! administrator's sessions, and the budget of the instances kept idle.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use laravel::container::singleton;

use crate::host::Budget;

/// Each field has its own lock, and none is held with another or across an `.await`: a method takes one, reads or
/// writes it, and lets it go before it waits for anything.
#[derive(Default)]
pub struct Extensions {
    /// The merged settings per extension: emptied when they are saved or the manifests load again.
    pub(crate) settings: Mutex<HashMap<String, BTreeMap<String, serde_json::Value>>>,
    /// The tasks running, by progress key: one run of each at a time, however it was started.
    pub(crate) running: Mutex<HashSet<String>>,
    /// Held while the first start runs, and set once everything started: a failed start is tried again at the next tick.
    pub(crate) watching: tokio::sync::Mutex<bool>,
    /// Sessions (device row, token) of the administrator account an extension with `admin` uses outside a user's request.
    pub(crate) admin_tokens: Mutex<HashMap<String, (i64, String)>>,
    /// Shared with each extension's instances, whose `Drop` cannot await to reach the service.
    pub(crate) budget: Arc<Budget>,
}

#[singleton]
async fn extensions() -> laravel::Result<Extensions> {
    Ok(Extensions::default())
}
