//! Segments from the chapter names first, then from TheIntroDB, then from SkipDB, then from IntroDB: the first
//! source that knows a kind of segment wins it.

use std::collections::BTreeMap;

use larafin_sdk::{Request, Segment, SegmentKind, host};
use serde::Deserialize;

const TICKS: f64 = 10_000_000.0;
/// Seconds a database's answer about an item is kept: segments found for a month, nothing found for three days.
const FOUND: u32 = 30 * 24 * 3600;
const EMPTY: u32 = 3 * 24 * 3600;
/// TheIntroDB's documented limit for `GET /media`: 30 calls every 10 seconds; each call waits its turn under it.
const INTRODB: (u32, u32) = (30, 10);
/// SkipDB's documented limit for `GET /api/segments`: 120 calls every 60 seconds; each call waits its turn under it.
const SKIPDB: (u32, u32) = (120, 60);

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    chapters: bool,
    theintrodb: bool,
    theintrodb_key: String,
    skipdb: bool,
    introdb: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { chapters: true, theintrodb: true, theintrodb_key: String::new(), skipdb: true, introdb: true }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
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

/// IntroDB's `GET /segments` (https://api.introdb.app/openapi.json): each segment is null when nobody timed it, else an
/// object with `start_ms`/`end_ms` (and `start_sec`/`end_sec`, unused here). Its `post_credits` has no kind here, so it is left out.
#[derive(Deserialize, Default)]
#[serde(default)]
struct IntroDbSegments {
    intro: Option<Span>,
    recap: Option<Span>,
    outro: Option<Span>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SkipDb {
    segments: BTreeMap<String, Option<Span>>,
}

/// `late`: the chapter starts in the second half, where a bare « générique » is the end credits and no intro is.
fn kind_of(name: &str, late: bool) -> Option<SegmentKind> {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let intro_word = name.split(|c: char| !c.is_alphanumeric()).any(|w| w == "intro");
    if has(&["recap", "previously", "précédemment", "résumé"]) {
        Some(SegmentKind::Recap)
    } else if has(&["credits", "ending", "outro", "générique de fin", "generique de fin"]) || name == "ed" {
        Some(SegmentKind::Outro)
    } else if (intro_word && !late) || has(&["opening", "ouverture", "générique de début", "generique de debut"]) || name == "op" {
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
            let kind = kind_of(c.name.as_deref()?, length > 0.0 && starts[i] * 2.0 > length)?;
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
    if !host::wait_turn("introdb", INTRODB.0, INTRODB.1, 20) {
        return Err("TheIntroDB busy: no turn within 20 s".into());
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
    if !host::wait_turn("skipdb", SKIPDB.0, SKIPDB.1, 20) {
        return Err("SkipDB busy: no turn within 20 s".into());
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

/// `tt` and 7 or 8 digits, the pattern IntroDB documents for `imdb_id`.
fn valid_imdb(id: &str) -> bool {
    id.strip_prefix("tt").is_some_and(|digits| (7..=8).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// The query for an episode (its season and number) or a movie; none when the ids do not allow one.
fn introdb_query(item: &Item) -> Option<String> {
    let imdb = id(ids(item), "Imdb").filter(|v| valid_imdb(v))?;
    if item.kind == "Episode" {
        let (season, number) = episode(item)?;
        Some(format!("imdb_id={imdb}&season={season}&episode={number}"))
    } else {
        Some(format!("imdb_id={imdb}&is_movie=true"))
    }
}

fn introdb_segments(found: IntroDbSegments, length: f64) -> Vec<Segment> {
    [(SegmentKind::Intro, found.intro), (SegmentKind::Recap, found.recap), (SegmentKind::Outro, found.outro)]
        .into_iter()
        .filter_map(|(kind, span)| segment(kind, &span?, length))
        .collect()
}

/// IntroDB documents no rate limit for reads, so no turn is waited for. A 404 is nothing known; any other failure is an error.
fn introdb(item: &Item, length: f64) -> Result<Vec<Segment>, String> {
    let Some(query) = introdb_query(item) else { return Ok(Vec::new()) };
    let answer = host::fetch(&Request::get(&format!("https://api.introdb.app/segments?{query}")))?;
    if answer.status == 404 {
        return Ok(Vec::new());
    }
    if answer.status != 200 {
        return Err(format!("IntroDB answered {}", answer.status));
    }
    let found: IntroDbSegments = answer.parse()?;
    Ok(introdb_segments(found, length))
}

type Source<'a> = &'a dyn Fn() -> Result<Vec<Segment>, String>;

fn lifetime(found: &[Segment]) -> u32 {
    if found.is_empty() { EMPTY } else { FOUND }
}

/// A database's answer about an item, kept in larafin's cache under `key`; an error is not kept.
fn remembered(key: &str, fetch: impl FnOnce() -> Result<Vec<Segment>, String>) -> Result<Vec<Segment>, String> {
    if let Some(text) = host::cache_get(key) {
        return Ok(crate::decode(text.as_bytes()));
    }
    let found = fetch()?;
    host::cache_put(key, &String::from_utf8_lossy(&crate::encode(&found)), lifetime(&found));
    Ok(found)
}

/// The segments the file's chapters and the databases know, by the first source that knows each kind.
pub fn detect(item: &Item) -> Result<Vec<Segment>, String> {
    if item.kind != "Movie" && item.kind != "Episode" {
        return Ok(Vec::new());
    }
    let settings: Settings = larafin_sdk::settings()?;
    let length = item.run_time_ticks.unwrap_or(0) as f64 / TICKS;
    let mut segments = if settings.chapters { from_chapters(&item, length) } else { Vec::new() };
    let sources: [(bool, Source); 3] = [
        (settings.theintrodb, &|| remembered(&format!("theintrodb:{}", item.id), || theintrodb(&item, &settings.theintrodb_key, length))),
        (settings.skipdb, &|| remembered(&format!("skipdb:{}", item.id), || skipdb(&item, length))),
        (settings.introdb, &|| remembered(&format!("introdb:{}", item.id), || introdb(item, length))),
    ];
    for (on, source) in sources {
        if on && segments.len() < 4 {
            match source() {
                Ok(found) => crate::merge(&mut segments, found),
                Err(e) => host::log(larafin_sdk::LogLevel::Warn, &e),
            }
        }
    }
    Ok(segments)
}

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
    fn intro_is_a_whole_word_in_the_first_half() {
        assert_eq!(kind_of("Introduction", false), None);
        assert_eq!(kind_of("Intro", false), Some(SegmentKind::Intro));
        assert_eq!(kind_of("Intro", true), None);
    }

    #[test]
    fn without_a_length_no_chapter_is_late() {
        let chapter = |s: i64, n: &str| Chapter { start_position_ticks: s * 10_000_000, name: Some(n.into()) };
        let item = Item { chapters: vec![chapter(1300, "Générique"), chapter(1400, "Fin")], ..Item::default() };
        let kinds: Vec<_> = from_chapters(&item, 0.0).iter().map(|s| s.kind).collect();
        assert_eq!(kinds, vec![SegmentKind::Intro]);
    }

    #[test]
    fn an_empty_answer_is_kept_shorter() {
        let found = [Segment { kind: SegmentKind::Intro, start_seconds: 0.0, end_seconds: 90.0 }];
        assert_eq!((lifetime(&found), lifetime(&[])), (FOUND, EMPTY));
        assert!(EMPTY < FOUND);
    }

    #[test]
    fn a_missing_end_runs_to_the_end() {
        let s = segment(SegmentKind::Outro, &Span { start_ms: Some(1_000_000.0), end_ms: None }, 1400.0).unwrap();
        assert_eq!((s.start_seconds, s.end_seconds), (1000.0, 1400.0));
        assert!(segment(SegmentKind::Intro, &Span { start_ms: Some(0.0), end_ms: Some(0.0) }, 1400.0).is_none());
    }

    #[test]
    fn introdb_answers_become_segments_in_seconds_of_the_file() {
        // A recorded answer: the shape the OpenAPI spec documents, with its null recap.
        let sample = r#"{"imdb_id":"tt0944947","media_type":"tv","is_movie":false,"season":1,"episode":1,
            "intro":{"start_ms":2500,"end_ms":58000,"start_sec":2.5,"end_sec":58,"confidence":0.92,"submission_count":14,"updated_at":"2026-09-12T21:03:17.409Z"},
            "recap":null,
            "outro":{"start_ms":1300000,"end_ms":1400000,"start_sec":1300,"end_sec":1400,"confidence":0.8,"submission_count":3,"updated_at":"2026-09-12T21:03:17.409Z"},
            "post_credits":null,"no_intro":false,"no_recap":true,"no_outro":false}"#;
        let found: IntroDbSegments = serde_json::from_str(sample).unwrap();
        let kinds: Vec<_> = introdb_segments(found, 1400.0).iter().map(|s| (s.kind, s.start_seconds, s.end_seconds)).collect();
        assert_eq!(kinds, vec![(SegmentKind::Intro, 2.5, 58.0), (SegmentKind::Outro, 1300.0, 1400.0)]);
    }

    #[test]
    fn an_answer_with_nothing_timed_is_no_segment() {
        let sample = r#"{"imdb_id":"tt0944947","media_type":"tv","intro":null,"recap":null,"outro":null,"post_credits":null,"no_intro":true}"#;
        let found: IntroDbSegments = serde_json::from_str(sample).unwrap();
        assert!(introdb_segments(found, 1400.0).is_empty());
    }

    #[test]
    fn introdb_queries_follow_the_documented_parameters() {
        let ids = |imdb: &str| BTreeMap::from([("Imdb".to_string(), imdb.to_string())]);
        let episode = Item { kind: "Episode".into(), parent_index_number: Some(1), index_number: Some(2), series_provider_ids: ids("tt0944947"), ..Item::default() };
        assert_eq!(introdb_query(&episode).as_deref(), Some("imdb_id=tt0944947&season=1&episode=2"));
        let movie = Item { kind: "Movie".into(), provider_ids: ids("tt0903747"), ..Item::default() };
        assert_eq!(introdb_query(&movie).as_deref(), Some("imdb_id=tt0903747&is_movie=true"));
        let no_number = Item { kind: "Episode".into(), series_provider_ids: ids("tt0944947"), ..Item::default() };
        assert_eq!(introdb_query(&no_number), None);
        let bad = Item { kind: "Movie".into(), provider_ids: ids("0903747"), ..Item::default() };
        assert_eq!(introdb_query(&bad), None);
        assert!(valid_imdb("tt0371746") && !valid_imdb("tt12") && !valid_imdb("tt12345abc"));
    }
}
