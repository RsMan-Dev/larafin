
use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(crate::jellyfin::api::tasks::run_due).every_minute();
    schedule.call(crate::jellyfin::api::remote::stop_inactive).every_minute();
    schedule.call(crate::models::Document::sweep).daily();
}
