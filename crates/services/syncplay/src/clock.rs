//! The time of the groups. It comes from `laravel::now()`, so that a test can move it.

pub(crate) fn now_ms() -> i64 {
    laravel::now().timestamp().as_millisecond()
}

pub(crate) fn iso(ms: i64) -> String {
    laravel::time::Timestamp::from_millisecond(ms).map(|t| t.to_string()).unwrap_or_default()
}
