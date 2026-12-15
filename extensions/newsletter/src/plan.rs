//! What the newsletter holds and when it is due, without I/O.

use serde::Deserialize;

pub const DAY: u64 = 86_400;
const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

/// A library item, as the Jellyfin API lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub series_id: Option<String>,
    pub series_name: Option<String>,
    pub parent_index_number: Option<u32>,
    pub index_number: Option<u32>,
    pub production_year: Option<u32>,
    pub date_created: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Digest {
    pub movies: Vec<Line>,
    pub series: Vec<Show>,
    pub albums: Vec<Line>,
}

#[derive(Debug, PartialEq)]
pub struct Line {
    pub id: String,
    pub title: String,
}

/// A series and its new episodes, as "S01E02 · Name" each; `id` is the series' (the episode's, without one).
#[derive(Debug, PartialEq)]
pub struct Show {
    pub id: String,
    pub name: String,
    pub episodes: Vec<String>,
}

impl Digest {
    pub fn len(&self) -> usize {
        self.movies.len() + self.albums.len() + self.series.iter().map(|show| show.episodes.len()).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The items of a digest; `entries` are the added items, in any order.
pub fn digest(entries: &[Entry]) -> Digest {
    let mut out = Digest::default();
    for entry in entries {
        match entry.kind.as_str() {
            "Movie" => out.movies.push(Line { id: entry.id.clone(), title: titled(entry) }),
            "MusicAlbum" => out.albums.push(Line { id: entry.id.clone(), title: titled(entry) }),
            "Episode" => {
                let id = entry.series_id.clone().unwrap_or_else(|| entry.id.clone());
                let label = format!("S{:02}E{:02} · {}", entry.parent_index_number.unwrap_or(0), entry.index_number.unwrap_or(0), entry.name);
                match out.series.iter_mut().find(|show| show.id == id) {
                    Some(show) => show.episodes.push(label),
                    None => out.series.push(Show { id, name: entry.series_name.clone().unwrap_or_default(), episodes: vec![label] }),
                }
            }
            _ => {}
        }
    }
    out
}

fn titled(entry: &Entry) -> String {
    match entry.production_year {
        Some(year) => format!("{} ({year})", entry.name),
        None => entry.name.clone(),
    }
}

/// The period a newsletter covers when nothing was sent before: a day or a week.
pub fn period(frequency: &str) -> u64 {
    if frequency == "daily" { DAY } else { 7 * DAY }
}

/// The time items must be added after to be in the next newsletter.
pub fn since(frequency: &str, last: Option<u64>, now: u64) -> u64 {
    last.unwrap_or_else(|| now.saturating_sub(period(frequency)))
}

/// Whether a newsletter is due: never twice on the same day. A daily one once 23 hours passed since the last (the
/// task's hour drifts); a weekly one on its day, or once a week passed since the last, so a missed day is caught up.
pub fn due(frequency: &str, weekday: &str, last: Option<u64>, now: u64) -> bool {
    let fresh = last.is_none_or(|at| at / DAY != now / DAY);
    if frequency == "daily" {
        fresh && last.is_none_or(|at| now.saturating_sub(at) >= DAY - 3600)
    } else {
        let on_day = DAYS[((now / DAY + 3) % 7) as usize] == weekday;
        (fresh && on_day) || last.is_some_and(|at| now.saturating_sub(at) >= 7 * DAY)
    }
}

/// The addresses of the setting, separated by commas.
pub fn recipients(list: &str) -> Vec<String> {
    list.split(',').map(str::trim).filter(|address| !address.is_empty()).map(String::from).collect()
}

/// Unix seconds of a Jellyfin date (`2026-12-01T10:00:00.0000000Z`), read as UTC.
pub fn unix(date: &str) -> Option<u64> {
    let num = |range: std::ops::Range<usize>| date.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Howard Hinnant's days_from_civil, as the recommendations extension.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, id: &str, name: &str) -> Entry {
        Entry { id: id.into(), name: name.into(), kind: kind.into(), ..Entry::default() }
    }

    fn episode(id: &str, series: &str, index: u32) -> Entry {
        Entry {
            series_id: Some(series.into()),
            series_name: Some(format!("Show {series}")),
            parent_index_number: Some(1),
            index_number: Some(index),
            ..entry("Episode", id, &format!("Ep {id}"))
        }
    }

    #[test]
    fn episodes_group_by_series_in_order() {
        let entries = [episode("e1", "s1", 1), episode("e2", "s2", 1), episode("e3", "s1", 2), entry("Folder", "f", "F")];
        let out = digest(&entries);
        assert!(out.movies.is_empty() && out.albums.is_empty());
        assert_eq!(out.series.len(), 2);
        assert_eq!(out.series[0].id, "s1");
        assert_eq!(out.series[0].episodes, vec!["S01E01 · Ep e1", "S01E02 · Ep e3"]);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn movies_and_albums_keep_their_year() {
        let mut film = entry("Movie", "m", "Film");
        film.production_year = Some(2026);
        let out = digest(&[film, entry("MusicAlbum", "a", "Album")]);
        assert_eq!(out.movies, vec![Line { id: "m".into(), title: "Film (2026)".into() }]);
        assert_eq!(out.albums, vec![Line { id: "a".into(), title: "Album".into() }]);
    }

    #[test]
    fn daily_is_due_once_a_day() {
        assert!(due("daily", "monday", None, 0));
        assert!(!due("daily", "monday", Some(100), 5000));
        assert!(due("daily", "monday", Some(100), DAY + 100));
        // The task's hour drifts: 23 hours are enough, but not two hours.
        assert!(!due("daily", "monday", Some(DAY - 3600), DAY + 3600));
    }

    #[test]
    fn weekly_is_due_on_its_day_only() {
        // 1970-01-01 was a Thursday.
        assert!(!due("weekly", "monday", None, 0));
        assert!(due("weekly", "thursday", None, 0));
        assert!(!due("weekly", "thursday", Some(0), 0));
        assert!(!due("weekly", "thursday", Some(0), 6 * DAY));
        assert!(due("weekly", "thursday", Some(0), 7 * DAY));
    }

    #[test]
    fn missed_day_is_caught_up_the_next_day() {
        // Sent on Thursday 1970-01-01, the Thursday after was missed: Friday sends.
        assert!(due("weekly", "thursday", Some(0), 8 * DAY));
        assert!(due("daily", "monday", Some(0), 2 * DAY));
    }

    #[test]
    fn never_twice_on_the_same_day() {
        assert!(!due("weekly", "thursday", Some(7 * DAY), 7 * DAY + 3600));
        assert!(!due("daily", "monday", Some(DAY + 10), 2 * DAY - 10));
        assert!(!due("daily", "monday", Some(2 * DAY), DAY));
        assert!(!due("weekly", "tuesday", Some(2 * DAY), DAY));
    }

    #[test]
    fn first_send_without_last_follows_the_day() {
        // 1970-01-04 was a Sunday.
        assert!(due("daily", "monday", None, 3 * DAY + 5));
        assert!(due("weekly", "sunday", None, 3 * DAY + 5));
        assert!(!due("weekly", "monday", None, 3 * DAY + 5));
    }

    #[test]
    fn first_newsletter_covers_one_period() {
        assert_eq!(since("daily", None, 10 * DAY), 9 * DAY);
        assert_eq!(since("weekly", None, 10 * DAY), 3 * DAY);
        assert_eq!(since("weekly", Some(5), 10 * DAY), 5);
    }

    #[test]
    fn recipients_are_split_and_trimmed() {
        assert_eq!(recipients(" a@x.fr, b@x.fr ,,"), vec!["a@x.fr", "b@x.fr"]);
        assert!(recipients(" , ").is_empty());
    }

    #[test]
    fn jellyfin_dates_are_unix_seconds() {
        assert_eq!(unix("1970-01-01T00:00:00.0000000Z"), Some(0));
        assert_eq!(unix("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(unix("2000-03-01T00:00:01"), Some(951_868_801));
        assert_eq!(unix("nope"), None);
    }
}
