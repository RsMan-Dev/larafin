//! Where larafin calls its extensions: each function picks the extensions that declare the hook.

mod auth;
mod brief;
mod events;
mod lyrics;
mod metadata;
mod playback;
mod route;
mod segments;
mod subtitles;
mod tasks;

pub use auth::check_password;
pub use brief::brief;
pub use events::{dispatch, event_name};
pub use lyrics::find_lyrics;
pub use metadata::{item_images, item_metadata};
pub use playback::{intros, playback_start};
pub use route::{Answer, handle, handle_within};
pub use segments::detect_segments;
pub use subtitles::{fetch_subtitle, search_subtitles};
pub(crate) use tasks::run_task;

use std::time::{Duration, Instant};

use crate::extensions::Extension;
use crate::host::{Pace, Port};

pub(crate) const STREAM_CAP: Duration = Duration::from_secs(60 * 60);

/// How often a streamed call's pace is checked.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// The epoch only stops running WebAssembly: a host call it waits on (ffmpeg, the database) is cut here.
pub(crate) async fn within<T>(budget: Duration, call: impl Future<Output = wasmtime::Result<T>>) -> wasmtime::Result<T> {
    tokio::time::timeout(budget, call).await.unwrap_or_else(|_| Err(wasmtime::Error::msg(format!("ran past its budget of {budget:?}"))))
}

/// A route's call: until its head goes out it has `budget`; then each gap between two writes may last `idle`, and the
/// stream `STREAM_CAP` in all. A write waiting for the client does not count; the call is dropped once one runs out.
pub(crate) async fn supervise<T>(port: &Port, budget: Duration, idle: Duration, call: impl Future<Output = wasmtime::Result<T>>) -> wasmtime::Result<T> {
    tokio::pin!(call);
    let start = Instant::now();
    loop {
        let (limit, reason) = match *port.pace.lock().unwrap() {
            Pace::Head => (start + budget, format!("ran past its budget of {budget:?}")),
            Pace::Idle(last) if last + idle < start + STREAM_CAP => (last + idle, format!("wrote nothing for {idle:?}")),
            Pace::Idle(_) | Pace::Sending => (start + STREAM_CAP, format!("ran past its cap of {STREAM_CAP:?}")),
        };
        let now = Instant::now();
        if now >= limit {
            return Err(wasmtime::Error::msg(reason));
        }
        tokio::select! {
            result = &mut call => return result,
            _ = tokio::time::sleep((limit - now).min(POLL)) => {}
        }
    }
}

pub(crate) fn failed(extension: &Extension, hook: &str, error: impl std::fmt::Display) {
    tracing::error!(extension = extension.manifest.id, hook, "{error}");
}
