//! The system log an extension writes to, and the offset of the server's time zone.

use crate::bindings::larafin::extension::types::LogLevel;
use crate::host::state::State;

impl State {
    pub(crate) async fn log(&mut self, level: LogLevel, message: String) {
        let id = &*self.id;
        match level {
            LogLevel::Debug => tracing::debug!(extension = id, "{message}"),
            LogLevel::Info => tracing::info!(extension = id, "{message}"),
            LogLevel::Warn => tracing::warn!(extension = id, "{message}"),
            LogLevel::Error => tracing::error!(extension = id, "{message}"),
        }
    }

    pub(crate) async fn utc_offset(&mut self) -> i32 {
        laravel::now().with_time_zone(laravel::time::tz::TimeZone::system()).offset().seconds()
    }
}
