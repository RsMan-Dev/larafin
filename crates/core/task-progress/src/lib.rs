//! The progress of a scheduled task, kept in the cache under one key per task: the runners that write it and the API that reads it both build the key here.

mod progress;

pub use progress::progress_key;
