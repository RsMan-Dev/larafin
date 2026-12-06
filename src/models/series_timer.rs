use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::{create, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use crate::models::{Item, Program, Timer};

/// A rule that books a timer for every programme to come with the title `name`; `keep_up_to` is how many of its recordings are kept (0 keeps all).
#[larafin_macros::extend_serialize]
#[model(table = "series_timers")]
#[serde(rename_all = "PascalCase")]
pub struct SeriesTimer {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[serde(serialize_with = "crate::jellyfin::resources::opt_id")]
    pub channel_id: Option<Uuid>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub record_any_channel: bool,
    pub record_new_only: bool,
    #[serde(skip_serializing)]
    pub days: db::Json<Vec<String>>,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub keep_up_to: i32,
    pub record_any_time: bool,
    pub skip_episodes_in_library: bool,
    pub keep_until: String,
    pub priority: i32,
    #[serde(skip_serializing)]
    pub start_date: Option<Timestamp>,
    #[serde(skip_serializing)]
    pub end_date: Option<Timestamp>,
    #[serde(skip_serializing)]
    pub program_id: Option<Uuid>,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,
}

/// Whether two instants start at the same time of day in `zone`, less than ten minutes apart (ShouldCancelTimerForSeriesTimer).
fn near_time_of_day(a: Timestamp, b: Timestamp, zone: &TimeZone) -> bool {
    let of_day = |t: Timestamp| {
        let z = t.to_zoned_datetime(zone.clone());
        i64::from(z.hour()) * 3600 + i64::from(z.minute()) * 60 + i64::from(z.second())
    };
    let gap = (of_day(a) - of_day(b)).rem_euclid(86_400);
    gap.min(86_400 - gap) < 600
}

impl SeriesTimer {
    /// Books a timer for each programme to come with this title (a first airing only if `record_new_only`), once per programme whatever the rule that booked it; an episode the rule no longer wants is cancelled, and one it alone had cancelled is booked again; an episode a user cancelled stays so.
    pub async fn schedule(&self) -> laravel::Result<()> {
        let now = laravel::now().timestamp();
        let mut query = Program::query().filter(Program::title.eq(&self.name) & Program::end_date.gt(now));
        if let (false, Some(channel)) = (self.record_any_channel, self.channel_id) {
            query = query.filter(Program::channel_id.eq(channel));
        }
        let zone = TimeZone::system();
        let on_day = |p: &Program| self.days.is_empty() || self.days.contains(&format!("{:?}", p.start_date.to_zoned_datetime(zone.clone()).weekday()));
        let at_time = |p: &Program| match self.start_date {
            Some(start) if !self.record_any_time => near_time_of_day(p.start_date, start, &zone),
            _ => true,
        };
        let programs: Vec<Program> = query.get().await?.into_iter().filter(on_day).collect();
        let mut in_library = HashSet::new();
        if self.skip_episodes_in_library {
            let titles: Vec<String> = programs.iter().map(|p| p.title.clone()).collect();
            let series: HashMap<Uuid, String> = Item::query().filter(Item::kind.eq("Series") & Item::name.is_in(titles)).get().await?.into_iter().map(|s| (s.id, s.name)).collect();
            let ids: Vec<Uuid> = series.keys().copied().collect();
            let episodes = Item::query().filter(Item::kind.eq("Episode") & Item::series_id.is_in(ids)).get().await?;
            in_library = episodes.iter().filter_map(|e| Some((series.get(&e.series_id?)?.clone(), e.parent_index_number?, e.index_number?))).collect();
        }
        // DefaultLiveTvService.cs:644-669: a programme off the rule's time, a repeat for a "new only" rule, an episode in the library get a cancelled timer.
        let wanted = |p: &Program| at_time(p) && !(self.record_new_only && p.is_repeat) && !matches!((p.season_number, p.episode_number), (Some(s), Some(e)) if in_library.contains(&(p.title.clone(), s, e)));
        // SearchForDuplicateShowIds: one airing of a show is booked, the earliest, past ones the rule recorded included.
        let done: Vec<Uuid> = Timer::query().filter(Timer::series_timer_id.eq(self.id) & Timer::status.is_in(["InProgress", "Completed"])).get().await?.into_iter().filter_map(|t| t.program_id).collect();
        let mut shows: HashSet<(String, String)> = Program::query().filter(Program::id.is_in(done)).get().await?.iter().filter_map(show_of).collect();
        let mut programs = programs;
        programs.sort_by_key(|p| p.start_date);
        let all: Vec<Uuid> = programs.iter().map(|p| p.id).collect();
        let ids: Vec<Uuid> = programs.iter().filter(|p| wanted(p) && show_of(p).is_none_or(|show| shows.insert(show))).map(|p| p.id).collect();
        // UpdateTimersForSeriesTimer: a rule change cancels the episodes it no longer wants and books again those it alone had cancelled.
        for mut timer in Timer::query().filter(Timer::series_timer_id.eq(self.id) & Timer::status.is_in(["New", "Cancelled"])).get().await? {
            let wanted = timer.program_id.is_some_and(|p| ids.contains(&p));
            if timer.status == "New" && !wanted && timer.start_date > now {
                update!(timer { status: "Cancelled".to_owned() }).await?;
                timer.announce("TimerCancelled").await?;
            } else if timer.status == "Cancelled" && !timer.is_manual && wanted {
                update!(timer { status: "New".to_owned() }).await?;
                timer.announce("TimerCreated").await?;
            }
        }
        // A timer cancelled with its series is gone in Jellyfin: it books nothing.
        let booked: HashSet<Uuid> = Timer::query().filter(Timer::program_id.is_in(&all)).get().await?.iter().filter(|t| t.status != "Cancelled" || t.series_timer_id.is_some()).filter_map(|t| t.program_id).collect();
        for program in programs.into_iter().filter(|p| !booked.contains(&p.id)) {
            let new = ids.contains(&program.id);
            let timer = create!(Timer { channel_id: program.channel_id, program_id: Some(program.id), series_timer_id: Some(self.id), name: program.title, start_date: program.start_date, end_date: program.end_date, pre_padding_seconds: self.pre_padding_seconds, post_padding_seconds: self.post_padding_seconds, status: if new { "New" } else { "Cancelled" }.to_owned(), priority: self.priority, keep_until: self.keep_until.clone() }).await?;
            if new {
                timer.announce("TimerCreated").await?;
            }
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

/// What makes two airings the same show: its episode numbers, else its episode title; none for a programme with neither.
fn show_of(p: &Program) -> Option<(String, String)> {
    match (p.season_number, p.episode_number, &p.episode_title) {
        (Some(s), Some(e), _) => Some((p.title.clone(), format!("{s}-{e}"))),
        (_, _, Some(title)) if !title.is_empty() => Some((p.title.clone(), title.clone())),
        _ => None,
    }
}
