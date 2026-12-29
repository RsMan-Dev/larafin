//! Parses TV paths: episode numbers and dates, season folders and series names.

use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::video::{format_3d, is_stub_file, is_video_file, stub_type};
use crate::expressions::{EPISODE_EXPRESSIONS, EpisodeExpression, MULTIPLE_EPISODE_EXPRESSIONS};
use crate::pattern::compile;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EpisodePath {
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub ending_episode: Option<i32>,
    pub series_name: Option<String>,
    pub success: bool,
    pub by_date: bool,
    pub year: Option<i32>,
    pub month: Option<i32>,
    pub day: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Episode {
    pub path: String,
    pub container: Option<String>,
    pub series_name: Option<String>,
    pub format_3d: Option<String>,
    pub is_3d: bool,
    pub is_stub: bool,
    pub stub_type: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub ending_episode: Option<i32>,
    pub year: Option<i32>,
    pub month: Option<i32>,
    pub day: Option<i32>,
    pub by_date: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeasonPath {
    pub season: Option<i32>,
    pub success: bool,
    pub is_season_folder: bool,
}

const SEASON_KEYWORDS: &str = "시즌|シーズン|сезон|season|sæson|saison|staffel|series|stagione|säsong|seizoen|seasong|sezon|sezona|sezóna|sezonul|série|séria|serie|seria|temporada|kausi";

static SEASON_KEYWORD: LazyLock<Regex> = LazyLock::new(|| compile(SEASON_KEYWORDS));
static SEASON_PRE: LazyLock<Regex> = LazyLock::new(|| {
    compile(&format!(
        r"^\s*(?<seasonnumber>(?>\d+))(?:st|nd|rd|th|\.)*(?!\s*[Ee]\d+)\s*(?:{SEASON_KEYWORDS})"
    ))
});
static SEASON_POST: LazyLock<Regex> = LazyLock::new(|| {
    compile(&format!(
        r"^\s*(?:{SEASON_KEYWORDS})\s*(?<seasonnumber>\d+?)(?=\d{{3,4}}p|[^\d]|$)(?!\s*[Ee]\d)"
    ))
});
// No IgnoreCase flag in Jellyfin: the letter is spelled [sS] instead.
static SEASON_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[sS](\d{1,4})(?!\d|[eE]\d)(?=\.|_|-|\[|\]|\s|$)").expect("season prefix"));
static SERIES_SEPARATORS: LazyLock<Regex> = LazyLock::new(|| compile(r"(?<=[^\s\._]{2})[\._]+|[\._]+(?=[^\s\._]{2})"));
static TITLE_WITH_YEAR: LazyLock<Regex> = LazyLock::new(|| compile(r"(?<title>.+?)\s*\((?<year>[0-9]{4})\)"));

/// Episode number, ending episode, series name and date of a path; not successful when nothing matches.
pub fn parse_episode_path(
    path: &str,
    is_directory: bool,
    is_named: Option<bool>,
    is_optimistic: Option<bool>,
    supports_absolute_numbers: Option<bool>,
    fill_extended_info: bool,
) -> EpisodePath {
    // Some expressions need an extension, which a directory does not have.
    let path = if is_directory {
        format!("{path}.mp4")
    } else {
        path.to_owned()
    };
    let usable = |e: &EpisodeExpression| {
        supports_absolute_numbers.is_none_or(|v| e.absolute_numbers == v)
            && is_named.is_none_or(|v| e.named == v)
            && is_optimistic.is_none_or(|v| e.optimistic == v)
    };
    let found = EPISODE_EXPRESSIONS
        .iter()
        .filter(|e| usable(e))
        .map(|e| parse_expression(&path, e))
        .find(|r| r.success);
    let Some(mut result) = found else {
        return EpisodePath::default();
    };
    if fill_extended_info {
        fill_additional(&path, &mut result);
        result.series_name = result
            .series_name
            .map(|n| n.trim().trim_matches(['_', '.', '-']).trim().to_owned());
    }
    result
}

/// One expression applied to a path. Success needs a match with enough groups.
fn parse_expression(path: &str, expression: &EpisodeExpression) -> EpisodePath {
    // WMC writes dates with underscores, the date formats use dashes.
    let name = if expression.by_date {
        path.replace('_', "-")
    } else {
        path.to_owned()
    };
    let caps = match expression.regex.captures(&name) {
        Ok(Some(caps)) if caps.len() >= 3 => caps,
        _ => return EpisodePath::default(),
    };
    let mut result = EpisodePath::default();
    if expression.by_date {
        let whole = caps.get(0).map_or("", |m| m.as_str());
        if let Some((year, month, day)) = parse_date(&caps, whole, expression.date_formats) {
            result.year = Some(year);
            result.month = Some(month);
            result.day = Some(day);
        }
        // Jellyfin counts any date match as a success, even when the date is not valid.
        result.success = true;
    } else if expression.named {
        result.season = int_group(&caps, "seasonnumber");
        result.episode = int_group(&caps, "epnumber");
        // A number followed by a digit, p or i is a resolution (1080p), not the end of a range.
        let ending = caps.name("endingepnumber").filter(|m| {
            name[m.end()..]
                .chars()
                .next()
                .is_none_or(|c| !"0123456789iIpP".contains(c))
        });
        let episode = result.episode;
        // A range cannot end before it starts: a lower number belongs to the title.
        result.ending_episode = ending
            .and_then(|m| m.as_str().parse().ok())
            .filter(|&e| episode.is_some_and(|ep| e >= ep));
        result.series_name = Some(caps.name("seriesname").map_or("", |m| m.as_str()).to_owned());
        result.success = result.episode.is_some();
    } else {
        result.season = caps.get(1).and_then(|m| m.as_str().parse().ok());
        result.episode = caps.get(2).and_then(|m| m.as_str().parse().ok());
        result.success = result.episode.is_some();
    }
    if result.season.is_some_and(implausible_season) {
        result.success = false;
    }
    result.by_date = expression.by_date;
    result
}

/// Season 200 to 1927 or above 2500 is a resolution or a title, as in Jellyfin.
fn implausible_season(season: i32) -> bool {
    (200..1928).contains(&season) || season > 2500
}

/// The date of a by-date match: the whole match must be one of the formats, and a valid calendar date.
fn parse_date(caps: &Captures, whole: &str, formats: &[&str]) -> Option<(i32, i32, i32)> {
    let group = |name: &str| caps.name(name).map_or("", |m| m.as_str());
    let (year, month, day) = (group("year"), group("month"), group("day"));
    let in_format = formats
        .iter()
        .any(|f| f.replace("yyyy", year).replace("MM", month).replace("dd", day) == whole);
    let (y, m, d) = (
        year.parse::<i32>().ok()?,
        month.parse::<i32>().ok()?,
        day.parse::<i32>().ok()?,
    );
    (in_format && is_valid_date(y, m, d)).then_some((y, m, d))
}

/// Gregorian calendar check, for years 1 to 9999 as .NET DateTime.
fn is_valid_date(year: i32, month: i32, day: i32) -> bool {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=days).contains(&day)
}

fn int_group(caps: &Captures, name: &str) -> Option<i32> {
    caps.name(name).and_then(|m| m.as_str().parse().ok())
}

/// Fills the series name and the ending episode from the named expressions, when the first pass lacks them.
fn fill_additional(path: &str, info: &mut EpisodePath) {
    let multiple = MULTIPLE_EPISODE_EXPRESSIONS.iter().filter(|e| e.named);
    let expressions: Vec<&EpisodeExpression> = if info.series_name.as_deref().is_none_or(str::is_empty) {
        EPISODE_EXPRESSIONS.iter().filter(|e| e.named).chain(multiple).collect()
    } else {
        multiple.collect()
    };
    for expression in expressions {
        let result = parse_expression(path, expression);
        if !result.success {
            continue;
        }
        if info.series_name.as_deref().is_none_or(str::is_empty) {
            info.series_name = result.series_name;
        }
        if info.ending_episode.is_none()
            && matches!((result.ending_episode, info.episode), (Some(e), Some(ep)) if e >= ep)
        {
            info.ending_episode = result.ending_episode;
        }
        if info.series_name.as_deref().is_some_and(|n| !n.is_empty())
            && (info.episode.is_none() || info.ending_episode.is_some())
        {
            break;
        }
    }
}

/// Episode information of a file or a folder; None for a file that is neither a video nor a stub, or when no episode matches.
pub fn resolve_episode(
    path: &str,
    is_directory: bool,
    is_named: Option<bool>,
    is_optimistic: Option<bool>,
    supports_absolute_numbers: Option<bool>,
    fill_extended_info: bool,
) -> Option<Episode> {
    let (container, is_stub) = if is_directory {
        (None, false)
    } else {
        let container = Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_owned);
        if is_video_file(path) {
            (container, false)
        } else if is_stub_file(path) {
            (container, true)
        } else {
            return None;
        }
    };
    let parsed = parse_episode_path(
        path,
        is_directory,
        is_named,
        is_optimistic,
        supports_absolute_numbers,
        fill_extended_info,
    );
    if !parsed.success && !is_stub {
        return None;
    }
    let format = format_3d(path);
    Some(Episode {
        path: path.to_owned(),
        container,
        series_name: parsed.series_name,
        is_3d: format.is_some(),
        format_3d: format,
        is_stub,
        stub_type: if is_stub { stub_type(path) } else { None },
        season: parsed.season,
        episode: parsed.episode,
        ending_episode: parsed.ending_episode,
        year: parsed.year,
        month: parsed.month,
        day: parsed.day,
        by_date: parsed.by_date,
    })
}

/// Season number of a season folder, from its name and the name of its parent folder.
pub fn parse_season_path(
    path: &str,
    parent_path: Option<&str>,
    special_aliases: bool,
    numeric_season_folders: bool,
) -> SeasonPath {
    let season = season_number(path, parent_path.map(name_of), special_aliases, numeric_season_folders);
    SeasonPath {
        season,
        success: season.is_some(),
        is_season_folder: season.is_some(),
    }
}

fn season_number(path: &str, parent: Option<&str>, special_aliases: bool, numeric_folders: bool) -> Option<i32> {
    let file_name = name_of(path);
    if let Some(season) = SEASON_PREFIX
        .captures(file_name)
        .ok()
        .flatten()
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse().ok())
    {
        return Some(season);
    }
    let mut name = clean_name(file_name);
    if let Some(parent) = parent.map(clean_name).filter(|p| !p.is_empty()) {
        name = remove_ignore_case(&name, &parent);
    }
    if special_aliases && (name.eq_ignore_ascii_case("specials") || name.eq_ignore_ascii_case("extras")) {
        return Some(0);
    }
    if numeric_folders && let Ok(season) = name.parse::<i32>() {
        return Some(season);
    }
    // A library without season keywords only takes folders that say "Season" or a similar word.
    let is_mixed = !numeric_folders && !special_aliases;
    let caps = SEASON_PRE
        .captures(&name)
        .ok()
        .flatten()
        .or_else(|| SEASON_POST.captures(&name).ok().flatten())?;
    if is_mixed && !SEASON_KEYWORD.is_match(file_name).unwrap_or(false) {
        return None;
    }
    caps.name("seasonnumber")?.as_str().parse().ok()
}

/// Series name of a path, when the path carries an episode-like marker with a season.
pub fn parse_series_path(path: &str) -> Option<String> {
    // Optimistic expressions read release names like "Silo.S03.1080p" as episodes, so they are skipped.
    EPISODE_EXPRESSIONS
        .iter()
        .filter(|e| !e.optimistic)
        .find_map(|e| parse_series_expression(path, e))
        .map(|name| name.trim_matches([' ', '_', '.', '-']).to_owned())
}

fn parse_series_expression(path: &str, expression: &EpisodeExpression) -> Option<String> {
    let caps = match expression.regex.captures(path) {
        Ok(Some(caps)) if caps.len() >= 3 && expression.named => caps,
        _ => return None,
    };
    if int_group(&caps, "seasonnumber").is_some_and(implausible_season) {
        return None;
    }
    let series = caps.name("seriesname").map_or("", |m| m.as_str());
    let has_season = caps.name("seasonnumber").is_some_and(|m| !m.as_str().is_empty());
    (has_season && !series.is_empty()).then(|| series.to_owned())
}

/// Series name and year of a folder: "Title (2022)" gives its title and year, else the name is cleaned.
pub fn resolve_series(path: &str) -> (String, Option<i32>) {
    let name = name_of(path);
    if let Some(caps) = TITLE_WITH_YEAR.captures(name).ok().flatten() {
        let title = caps.name("title").map_or("", |m| m.as_str());
        return (title.trim().to_owned(), int_group(&caps, "year"));
    }
    let series = parse_series_path(path).unwrap_or_else(|| name.to_owned());
    (SERIES_SEPARATORS.replace_all(&series, " ").trim().to_owned(), None)
}

/// Last component of a path, empty when it has none.
fn name_of(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Name without the separators that Jellyfin strips before it matches season folders.
fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '.' | '_' | '-' | '[' | ']'))
        .collect()
}

/// Removes every case-insensitive occurrence of `part` from `text`.
fn remove_ignore_case(text: &str, part: &str) -> String {
    Regex::new(&format!("(?i){}", fancy_regex::escape(part)))
        .expect("escaped text")
        .replace_all(text, "")
        .into_owned()
}

#[cfg(test)]
mod tests;
