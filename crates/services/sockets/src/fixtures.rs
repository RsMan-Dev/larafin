//! Test helpers: what a socket's receiver holds, read without waiting.

use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

/// Every message waiting on the socket, parsed, in the order they were sent.
pub(crate) fn drain(outbox: &mut UnboundedReceiver<String>) -> Vec<Value> {
    std::iter::from_fn(|| outbox.try_recv().ok()).map(|text| serde_json::from_str(&text).unwrap_or_default()).collect()
}
