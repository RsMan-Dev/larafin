//! Schedules Direct, as Jellyfin's SchedulesDirect provider: a token from the account, the lineup's stations as guide channels,
//! and each mapped station's programmes for the guide window: one schedule request per station for all its days, then the
//! programme details in batches of 5000 ids.

mod images;
mod programs;
mod replies;
mod session;

pub use session::{Account, Session, countries, password_hash, validate};
