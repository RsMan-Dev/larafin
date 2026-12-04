use std::collections::HashSet;

use laravel::db;
use laravel::model::{create, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Program, Timer};

/// A rule that books a timer for every programme to come with the title `name`; `keep_up_to` is how many of its recordings are kept (0 keeps all).
#[model(table = "series_timers")]
pub struct SeriesTimer {
    pub id: Uuid,
    pub channel_id: Option<Uuid>,
    pub name: String,
    pub record_any_channel: bool,
    pub record_new_only: bool,
    pub days: db::Json<Vec<String>>,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub keep_up_to: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl SeriesTimer {
    /// Books a timer for each programme to come with this title (a first airing only if `record_new_only`), once per programme whatever the rule that booked it; a timer already booked, even cancelled, stays as it is.
    pub async fn schedule(&self) -> laravel::Result<()> {
        let now = laravel::now().timestamp();
        let mut query = Program::query().filter(Program::title.eq(&self.name) & Program::start_date.gt(now));
        if let (false, Some(channel)) = (self.record_any_channel, self.channel_id) {
            query = query.filter(Program::channel_id.eq(channel));
        }
        let zone = laravel::time::tz::TimeZone::system();
        let on_day = |p: &Program| self.days.is_empty() || self.days.contains(&format!("{:?}", p.start_date.to_zoned_datetime(zone.clone()).weekday()));
        // DefaultLiveTvService.cs:644-669: a "new episodes only" rule skips the repeats.
        let wanted = |p: &Program| on_day(p) && !(self.record_new_only && p.is_repeat);
        let programs: Vec<Program> = query.get().await?.into_iter().filter(wanted).collect();
        let ids: Vec<Uuid> = programs.iter().map(|p| p.id).collect();
        let booked: HashSet<Uuid> = Timer::query().filter(Timer::program_id.is_in(&ids)).get().await?.iter().filter_map(|t| t.program_id).collect();
        for program in programs.into_iter().filter(|p| !booked.contains(&p.id)) {
            create!(Timer { channel_id: program.channel_id, program_id: Some(program.id), series_timer_id: Some(self.id), name: program.title, start_date: program.start_date, end_date: program.end_date, pre_padding_seconds: self.pre_padding_seconds, post_padding_seconds: self.post_padding_seconds, status: "New".to_owned() }).await?;
        }
        Ok(())
    }

    /// Runs `schedule` for every series timer; the guide refresh calls it so new programmes get booked.
    pub async fn schedule_all() -> laravel::Result<()> {
        for series in Self::query().get().await? {
            series.schedule().await?;
        }
        Ok(())
    }
}
