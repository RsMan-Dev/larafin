//! Segments from the chapter names first, then from TheIntroDB, then from SkipDB: the first source
//! that knows a kind of segment wins it.

use std::collections::BTreeMap;

use larafin_sdk::{Extension, Request, Segment, SegmentKind, host, serde_json};
use serde::Deserialize;

const TICKS: f64 = 10_000_000.0;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    chapters: bool,
    theintrodb: bool,
    theintrodb_key: String,
    skipdb: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { chapters: true, theintrodb: true, theintrodb_key: String::new(), skipdb: true }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Item {
    #[serde(rename = "Type")]
    kind: String,
    parent_index_number: Option<i32>,
    index_number: Option<i32>,
    run_time_ticks: Option<i64>,
    provider_ids: BTreeMap<String, String>,
    series_provider_ids: BTreeMap<String, String>,
    chapters: Vec<Chapter>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Chapter {
    start_position_ticks: i64,
    name: Option<String>,
}

/// `start_ms`/`end_ms` as both databases send them; a missing end runs to the end of the file.
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Span {
    start_ms: Option<f64>,
    end_ms: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IntroDb {
    intro: Vec<Span>,
    recap: Vec<Span>,
    credits: Vec<Span>,
    preview: Vec<Span>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SkipDb {
    segments: BTreeMap<String, Option<Span>>,
}

/// `late`: the chapter starts in the second half, where a bare « générique » is the end credits.
fn kind_of(name: &str, late: bool) -> Option<SegmentKind> {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["recap", "previously", "précédemment", "résumé"]) {
        Some(SegmentKind::Recap)
    } else if has(&["credits", "ending", "outro", "générique de fin", "generique de fin"]) || name == "ed" {
        Some(SegmentKind::Outro)
    } else if has(&["intro", "opening", "ouverture", "générique de début", "generique de debut"]) || name == "op" {
        Some(SegmentKind::Intro)
    } else if has(&["preview", "next time", "prochainement", "aperçu", "bande-annonce"]) {
        Some(SegmentKind::Preview)
    } else if has(&["générique", "generique"]) {
        Some(if late { SegmentKind::Outro } else { SegmentKind::Intro })
    } else {
        None
    }
}

/// A chapter whose name says what it is spans to the next chapter's start.
fn from_chapters(item: &Item, length: f64) -> Vec<Segment> {
    let starts: Vec<f64> = item.chapters.iter().map(|c| c.start_position_ticks as f64 / TICKS).collect();
    item.chapters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let kind = kind_of(c.name.as_deref()?, starts[i] * 2.0 > length)?;
            let end = starts.get(i + 1).copied().unwrap_or(length);
            (end > starts[i]).then(|| Segment { kind, start_seconds: starts[i], end_seconds: end })
        })
        .collect()
}

fn segment(kind: SegmentKind, span: &Span, length: f64) -> Option<Segment> {
    let start = span.start_ms.unwrap_or(0.0) / 1000.0;
    let end = span.end_ms.map_or(length, |e| e / 1000.0);
    (end > start).then_some(Segment { kind, start_seconds: start, end_seconds: end })
}

fn episode(item: &Item) -> Option<(i32, i32)> {
    Some((item.parent_index_number?, item.index_number?))
}

/// The show's ids for an episode, the item's own for a movie.
fn ids(item: &Item) -> &BTreeMap<String, String> {
    if item.kind == "Episode" { &item.series_provider_ids } else { &item.provider_ids }
}

fn id<'a>(ids: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    ids.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}

fn theintrodb(item: &Item, key: &str, length: f64) -> Result<Vec<Segment>, String> {
    let ids = ids(item);
    let mut query = match (id(ids, "Tvdb"), id(ids, "Tmdb"), id(ids, "Imdb")) {
        (Some(tvdb), _, _) => format!("tvdb_id={tvdb}"),
        (_, Some(tmdb), _) => format!("tmdb_id={tmdb}"),
        (_, _, Some(imdb)) => format!("imdb_id={}", larafin_sdk::encode(imdb)),
        _ => return Ok(Vec::new()),
    };
    if item.kind == "Episode" {
        let Some((season, number)) = episode(item) else { return Ok(Vec::new()) };
        query += &format!("&season={season}&episode={number}");
    }
    if length > 0.0 {
        query += &format!("&duration_ms={}", (length * 1000.0) as i64);
    }
    let mut request = Request::get(&format!("https://api.theintrodb.org/v4/media?{query}")).with_header("accept", "application/json");
    if !key.is_empty() {
        request = request.with_header("authorization", &format!("Bearer {key}"));
    }
    let answer = host::fetch(&request)?;
    if answer.status == 404 {
        return Ok(Vec::new());
    }
    let found: IntroDb = answer.parse()?;
    let kinds = [(SegmentKind::Intro, &found.intro), (SegmentKind::Recap, &found.recap), (SegmentKind::Outro, &found.credits), (SegmentKind::Preview, &found.preview)];
    Ok(kinds.into_iter().flat_map(|(kind, spans)| spans.iter().filter_map(move |s| segment(kind, s, length))).collect())
}

fn skipdb(item: &Item, length: f64) -> Result<Vec<Segment>, String> {
    let Some(imdb) = id(ids(item), "Imdb") else { return Ok(Vec::new()) };
    let mut query = format!("imdb_id={}", larafin_sdk::encode(imdb));
    if item.kind == "Episode" {
        let Some((season, number)) = episode(item) else { return Ok(Vec::new()) };
        query += &format!("&season={season}&episode={number}");
    }
    if length > 0.0 {
        query += &format!("&duration={}", length.round() as i64);
    }
    let answer = host::fetch(&Request::get(&format!("https://api.skipdb.tv/api/segments?{query}")))?;
    if answer.status == 404 {
        return Ok(Vec::new());
    }
    let found: SkipDb = answer.parse()?;
    let kind = |name: &str| match name {
        "intro" => Some(SegmentKind::Intro),
        "recap" => Some(SegmentKind::Recap),
        "outro" => Some(SegmentKind::Outro),
        "preview" => Some(SegmentKind::Preview),
        _ => None,
    };
    Ok(found.segments.iter().filter_map(|(name, span)| segment(kind(name)?, span.as_ref()?, length)).collect())
}

/// Adds the segments of kinds not found yet.
fn merge(into: &mut Vec<Segment>, found: Vec<Segment>) {
    let known: Vec<SegmentKind> = into.iter().map(|s| s.kind).collect();
    into.extend(found.into_iter().filter(|s| !known.contains(&s.kind)));
}

type Source<'a> = &'a dyn Fn() -> Result<Vec<Segment>, String>;

struct Chapters;

impl Extension for Chapters {
    fn detect_segments(item: String) -> Result<Vec<Segment>, String> {
        let item: Item = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        if item.kind != "Movie" && item.kind != "Episode" {
            return Ok(Vec::new());
        }
        let settings: Settings = larafin_sdk::settings()?;
        let length = item.run_time_ticks.unwrap_or(0) as f64 / TICKS;
        let mut segments = if settings.chapters { from_chapters(&item, length) } else { Vec::new() };
        let sources: [(bool, Source); 2] =
            [(settings.theintrodb, &|| theintrodb(&item, &settings.theintrodb_key, length)), (settings.skipdb, &|| skipdb(&item, length))];
        for (on, source) in sources {
            if on && segments.len() < 4 {
                match source() {
                    Ok(found) => merge(&mut segments, found),
                    Err(e) => host::log(larafin_sdk::LogLevel::Warn, &e),
                }
            }
        }
        Ok(segments)
    }
}

larafin_sdk::export!(Chapters);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_chapters_become_segments() {
        let chapter = |s: i64, n: &str| Chapter { start_position_ticks: s * 10_000_000, name: Some(n.into()) };
        let item = Item { chapters: vec![chapter(0, "Previously on"), chapter(60, "Opening"), chapter(150, "Chapter 3"), chapter(1300, "End Credits")], ..Item::default() };
        let french = Item { chapters: vec![chapter(0, "Ouverture"), chapter(30, "Milieu"), chapter(1300, "Générique")], ..Item::default() };
        let kinds_fr: Vec<_> = from_chapters(&french, 1400.0).iter().map(|s| s.kind).collect();
        assert_eq!(kinds_fr, vec![SegmentKind::Intro, SegmentKind::Outro]);
        let found = from_chapters(&item, 1400.0);
        let kinds: Vec<_> = found.iter().map(|s| (s.kind, s.start_seconds, s.end_seconds)).collect();
        assert_eq!(kinds, vec![(SegmentKind::Recap, 0.0, 60.0), (SegmentKind::Intro, 60.0, 150.0), (SegmentKind::Outro, 1300.0, 1400.0)]);
    }

    #[test]
    fn a_missing_end_runs_to_the_end() {
        let s = segment(SegmentKind::Outro, &Span { start_ms: Some(1_000_000.0), end_ms: None }, 1400.0).unwrap();
        assert_eq!((s.start_seconds, s.end_seconds), (1000.0, 1400.0));
        assert!(segment(SegmentKind::Intro, &Span { start_ms: Some(0.0), end_ms: Some(0.0) }, 1400.0).is_none());
    }
}
