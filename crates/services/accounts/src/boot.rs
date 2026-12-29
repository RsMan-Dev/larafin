//! When this process started serving: the dashboard's sessions and devices count from it.

/// When this process started serving; forced by the first server tick.
// It stays a static: a `LazyLock` set once and never written again, a constant of the process, which the monitor
// forces at boot and the sessions read without passing through the container.
pub static BOOTED: std::sync::LazyLock<i64> = std::sync::LazyLock::new(|| laravel::now().timestamp().as_second());
