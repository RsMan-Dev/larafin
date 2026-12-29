//! The channel and programme shapes of the Live TV responses, as Jellyfin writes them.

use std::collections::{HashMap, HashSet};

use laravel::str::Uuid;

use larafin_db::{Program, SeriesTimer, Timer};

/// What a channel response knows beyond the channels: the server, the favorites of the user (`None` without one), the programmes on air.
#[derive(Default)]
pub struct ChannelView {
    pub server_id: String,
    pub favorites: Option<HashSet<String>>,
    /// By channel id, the rating of the user: `true` liked, `false` disliked.
    pub likes: HashMap<String, bool>,
    pub airing: HashMap<Uuid, Program>,
    /// The channel of `GET /LiveTv/Channels/{id}`, which shows its detail; a list does not.
    pub detail: bool,
}

impl ChannelView {
    pub fn visible(&self, key: &str) -> bool {
        key != "Detail" || self.detail
    }
}

pub(crate) type TimerStatus = (Option<String>, Option<String>, Option<String>);

/// What a programme response knows beyond the programmes: the server, and the timers that record them.
#[derive(Default)]
pub struct ProgramView {
    pub server_id: String,
    /// By programme id: the timer id, the series timer id and the status a timer shows.
    pub timers: HashMap<Uuid, TimerStatus>,
    /// Lists show Genres only when `Fields` asks for them, as Jellyfin's.
    pub hide_genres: bool,
    /// By channel id, the names a single programme or a timer's programme shows; lists show none, as Jellyfin's.
    pub channel_names: Option<HashMap<Uuid, String>>,
}

impl ProgramView {
    /// The view of `programs`, each marked with its timer and with the series timer of its title, as Jellyfin's guide marks them.
    pub async fn of<'a>(server_id: &str, programs: impl IntoIterator<Item = &'a Program>, hide_genres: bool) -> laravel::Result<Self> {
        let programs: Vec<&Program> = programs.into_iter().collect();
        let ids: Vec<Uuid> = programs.iter().map(|p| p.id).collect();
        let titles: Vec<String> = programs.iter().map(|p| p.title.clone()).collect();
        let booked: HashMap<Uuid, Timer> = Timer::query().filter(Timer::program_id.is_in(&ids) & Timer::status.ne("Cancelled")).get().await?.into_iter().filter_map(|t| Some((t.program_id?, t))).collect();
        let series: HashMap<String, Uuid> = SeriesTimer::query().filter(SeriesTimer::name.is_in(titles)).get().await?.into_iter().map(|s| (s.name, s.id)).collect();
        let timers = programs.iter().filter_map(|p| {
            let timer = booked.get(&p.id);
            let series = series.get(&p.title).copied().or(timer.and_then(|t| t.series_timer_id));
            let status = timer.map(|t| t.status.clone()).filter(|s| s != "Error");
            (timer.is_some() || series.is_some()).then(|| (p.id, (timer.map(|t| t.id.simple().to_string()), series.map(|s| s.simple().to_string()), status)))
        });
        Ok(Self { server_id: server_id.to_owned(), timers: timers.collect(), hide_genres, channel_names: None })
    }

    pub fn visible(&self, key: &str) -> bool {
        key != "Genres" || !self.hide_genres
    }
}
