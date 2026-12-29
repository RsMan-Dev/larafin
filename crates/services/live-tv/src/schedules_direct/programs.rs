//! The programmes of the guide window: each mapped station's schedule, the details of its airings, and each airing as the guide reads it.

use std::collections::HashMap;

use laravel::http::client;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use super::images::will_be_cached;
use super::replies::{Day, Details, ScheduledProgram};
use super::session::{API, Session, parse};
use crate::xmltv::{GuideProgram, Kinds};

/// Jellyfin's guide window: now and the 7 default guide days.
const GUIDE_DAYS: i64 = 7;

/// The most programme ids one `/programs` request takes.
const MAX_PROGRAMS_PER_REQUEST: usize = 5000;

/// Codes saying a station or a day will never have a schedule, so it is skipped rather than failing the station.
const NEVER_CODES: [i64; 4] = [7020, 7030, 2200, 2201];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleRequest<'a> {
    #[serde(rename = "stationID")]
    station_id: &'a str,
    date: &'a [String],
}

impl Session<'_> {
    /// The programmes of each station for the guide window; a station that cannot be read is skipped, so its old programmes stay.
    pub async fn programs(&mut self, stations: &[String]) -> Vec<GuideProgram> {
        let dates = guide_dates();
        let mut programs = Vec::new();
        for station in stations {
            match self.station_programs(station, &dates).await {
                Ok(found) => programs.extend(found),
                Err(error) => tracing::warn!(?error, station, "Schedules Direct station skipped"),
            }
        }
        programs
    }

    async fn station_programs(&mut self, station: &str, dates: &[String]) -> laravel::Result<Vec<GuideProgram>> {
        let body = [ScheduleRequest { station_id: station, date: dates }];
        let value = self.call(|t| client::post(format!("{API}/schedules")).json(&body).header("token", t)).await?;
        let days: Vec<Day> = match value {
            Value::Array(_) => parse(value)?,
            _ => vec![parse(value)?],
        };
        let mut scheduled = Vec::new();
        for day in days {
            match day.code.unwrap_or(0) {
                0 => scheduled.extend(day.programs),
                code if NEVER_CODES.contains(&code) => {}
                _ => return Err(laravel::abort(500)),
            }
        }
        let mut ids: Vec<String> = scheduled.iter().filter_map(|p| p.program_id.clone()).filter(|id| !id.is_empty()).collect();
        ids.sort();
        ids.dedup();
        let mut details = Vec::with_capacity(ids.len());
        for batch in ids.chunks(MAX_PROGRAMS_PER_REQUEST) {
            let value = self.call(|t| client::post(format!("{API}/programs")).json(batch).header("token", t)).await?;
            let found: Vec<Details> = parse(value)?;
            details.extend(found.into_iter().filter(|d| d.code.unwrap_or(0) == 0));
        }
        let by_id: HashMap<&str, &Details> = details.iter().map(|d| (d.program_id.as_str(), d)).collect();
        // Artwork uris are ephemeral, so the index is asked for fresh, and only for the programmes that get cached.
        let mut image_ids: Vec<String> = scheduled.iter().filter(|a| will_be_cached(a)).filter_map(|a| a.program_id.clone()).filter(|id| by_id.get(id.as_str()).is_some_and(|d| d.has_image_artwork)).collect();
        image_ids.sort();
        image_ids.dedup();
        let images = self.images(&image_ids, &dates[0]).await;
        let mut programs = Vec::with_capacity(scheduled.len());
        for airing in &scheduled {
            let Some(id) = airing.program_id.as_deref().filter(|id| !id.is_empty()) else { continue };
            // A programme without details (queued, or refused) fails the station, which keeps its previous programmes.
            let Some(detail) = by_id.get(id) else { return Err(laravel::abort(500)) };
            let art = self.artwork(airing, detail, &images).await;
            if let Some(program) = guide_program(station, airing, detail, art) {
                programs.push(program);
            }
        }
        Ok(programs)
    }
}

/// The dates (UTC, `YYYY-MM-DD`) of the guide window: today and the guide days after it.
fn guide_dates() -> Vec<String> {
    let now = laravel::now().timestamp().as_second();
    (0..=GUIDE_DAYS).filter_map(|day| Timestamp::from_second(now + day * 86_400).ok()).map(|t| t.to_string()[..10].to_owned()).collect()
}

/// A scheduled airing with its details, as Jellyfin's `GetProgram`: no start, no programme; the id keeps the start.
fn guide_program(station: &str, airing: &ScheduledProgram, detail: &Details, art: [Option<String>; 3]) -> Option<GuideProgram> {
    let start: Timestamp = airing.air_date_time.as_deref()?.parse().ok()?;
    let stop = Timestamp::from_second(start.as_second() + airing.duration).ok()?;
    let entity = detail.entity_type.as_deref().unwrap_or_default();
    let program_id = airing.program_id.as_deref().unwrap_or_default();
    let genres: Vec<String> = detail.genres.iter().map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()).collect();
    let has_genre = |name: &str| genres.iter().any(|g| g.eq_ignore_ascii_case(name));
    let episode = detail.metadata.iter().find_map(|m| m.gracenote.as_ref());
    let movie = entity.eq_ignore_ascii_case("movie");
    let series = entity.eq_ignore_ascii_case("episode") || (program_id.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("SH")) && program_id.len() >= 14);
    let year = detail.movie.as_ref().and_then(|m| m.year.as_deref()).and_then(|y| y.parse().ok()).or_else(|| detail.original_air_date.as_deref().and_then(|d| d.get(..4)?.parse().ok()));
    let [icon, thumb, backdrop] = art;
    Some(GuideProgram {
        channel: station.to_owned(),
        start,
        stop,
        title: detail.titles.first().and_then(|t| t.title120.clone()).unwrap_or_else(|| "Unknown".into()),
        sub_title: detail.episode_title150.clone(),
        desc: detail.descriptions.as_ref().and_then(|d| d.description1000.first().or(d.description100.first())).and_then(|t| t.description.clone()),
        categories: genres.clone(),
        season: episode.filter(|_| series).and_then(|e| e.season),
        episode: episode.filter(|_| series).and_then(|e| e.episode).filter(|n| *n > 0),
        year,
        is_repeat: airing.new.is_none(),
        is_live: airing.live_tape_delay.as_deref().is_some_and(|d| d.eq_ignore_ascii_case("live")),
        is_premiere: airing.premiere || airing.is_premiere_or_finale.as_deref().is_some_and(|p| p.contains("premiere")),
        icon,
        thumb,
        backdrop,
        logo: None,
        community_rating: None,
        rating: detail.content_rating.first().and_then(|r| r.code.as_deref()).map(|c| c.replace("TV", "TV-").replace("--", "-")).filter(|c| !["n/a", "approved", "not rated", "passed"].contains(&c.to_ascii_lowercase().as_str())),
        kinds: Kinds {
            movie,
            series,
            news: has_genre("news"),
            sports: entity.eq_ignore_ascii_case("sports"),
            kids: detail.audience.as_deref().is_some_and(|a| a.eq_ignore_ascii_case("children")) || has_genre("children"),
        },
    })
}
