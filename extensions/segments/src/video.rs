//! Intros: the longest run of frames two episodes of a season share at a steady offset. Credits: the
//! last minutes' first stretch of mostly dark frames. Episodes already done are skipped next time.

use std::collections::BTreeMap;

use larafin_sdk::{Frame, LogLevel, Request, Segment, SegmentKind, host};
use serde::Deserialize;

/// Bits two frame hashes may differ by and still be the same picture.
const SAME: u32 = 8;
const DARK: u8 = 32;
const RATE: f64 = 1.0;
/// Frames a shared stretch may skip over: a sparkling shot sampled at another phase misses for 6 s (Frieren's opening),
/// and two unrelated frames match by chance about once in 10^9.
const GAP: usize = 8;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    fingerprints: bool,
    intro_minutes: f64,
    credits_minutes: f64,
    min_intro_seconds: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { fingerprints: true, intro_minutes: 10.0, credits_minutes: 5.0, min_intro_seconds: 15.0 }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Episode>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
struct Episode {
    id: String,
    season_id: Option<String>,
    index_number: Option<i32>,
    run_time_ticks: Option<i64>,
}

/// In seconds of the first episode.
#[derive(Debug, PartialEq)]
struct Shared {
    a: (f64, f64),
}

/// The longest stretch where `a[i]` matches `b[i + shift]` or the frame after it (the two episodes sample a moving picture
/// up to a second apart), holes of up to `GAP` frames allowed (fast cuts match only some of their frames), with at least
/// `min / 2` matches that are not dark (black frames match everywhere).
fn shared(a: &[Frame], b: &[Frame], min: usize) -> Option<Shared> {
    let mut best: Option<(usize, usize, isize)> = None;
    let n = a.len() as isize;
    let m = b.len() as isize;
    let matches = |i: isize, j: isize| {
        j >= 0 && j < m && {
            let (x, y) = (&a[i as usize], &b[j as usize]);
            (x.hash ^ y.hash).count_ones() <= SAME || (blank(x) && blank(y))
        }
    };
    for shift in -(n - 1)..m {
        let (mut start, mut last, mut lit) = (None, 0usize, 0usize);
        for i in 0..=n {
            if let Some(s) = start.filter(|_| i == n || i as usize - last > GAP + 1) {
                if lit >= min / 2 && last + 1 - s >= min && best.is_none_or(|(_, l, _)| last + 1 - s > l) {
                    best = Some((s, last + 1 - s, shift));
                }
                (start, lit) = (None, 0);
            }
            // Black matches everywhere: a stretch starts and ends on a frame that is not, so fades around the intro stay out.
            if i < n && a[i as usize].luma > DARK && (matches(i, i + shift) || matches(i, i + shift + 1)) {
                start.get_or_insert(i as usize);
                last = i as usize;
                lit += usize::from(!blank(&a[i as usize]));
            }
        }
    }
    let (s, len, _) = best?;
    Some(Shared { a: (a[s].seconds, a[s + len - 1].seconds + 1.0 / RATE) })
}

/// Nearly black or white: the hash of a flat picture is noise (white flashes cut fast intros apart).
fn blank(frame: &Frame) -> bool {
    frame.luma <= DARK || frame.luma >= u8::MAX - DARK
}

/// The earliest dark frame from which 85 % of the rest is dark, if that stretch lasts 20 seconds.
fn credits(frames: &[Frame], end: f64) -> Option<f64> {
    let mut dark_after = 0usize;
    let mut start = None;
    for (i, frame) in frames.iter().enumerate().rev() {
        dark_after += usize::from(frame.luma <= DARK);
        if frame.luma <= DARK && dark_after * 100 >= (frames.len() - i) * 85 {
            start = Some(frame.seconds);
        }
    }
    start.filter(|s| end - s >= 20.0)
}

fn episodes() -> Result<Vec<Episode>, String> {
    let request = Request::get("/Items?Recursive=true&IncludeItemTypes=Episode&Fields=RunTimeTicks&SortBy=SortName");
    let page: Page = host::api(&request)?.parse()?;
    Ok(page.items)
}

fn length(episode: &Episode) -> f64 {
    episode.run_time_ticks.unwrap_or(0) as f64 / 10_000_000.0
}

/// Bumped with the detector: episodes a weaker version found nothing in are looked at again.
const DONE: &str = "done2";

fn done(id: &str) -> bool {
    host::get(&format!("{DONE}:{id}")).is_some()
}

/// Opening frames of each episode, kept only for the season being worked on.
fn season(episodes: &[Episode], settings: &Settings) -> Result<(), String> {
    let opening = |e: &Episode| host::frames(&e.id, 0.0, (settings.intro_minutes * 60.0).min(length(e) * 0.4), RATE);
    let frames: Vec<Vec<Frame>> = episodes.iter().map(|e| opening(e).unwrap_or_default()).collect();
    let min = (settings.min_intro_seconds * RATE) as usize;
    for (i, episode) in episodes.iter().enumerate() {
        if done(&episode.id) {
            continue;
        }
        let neighbours = [i + 1, i.wrapping_sub(1), i + 2, i.wrapping_sub(2)];
        let intro = neighbours.iter().filter_map(|&j| shared(&frames[i], frames.get(j)?, min)).max_by(|x, y| (x.a.1 - x.a.0).total_cmp(&(y.a.1 - y.a.0)));
        let mut segments: Vec<Segment> = intro.map(|s| Segment { kind: SegmentKind::Intro, start_seconds: s.a.0, end_seconds: s.a.1 }).into_iter().collect();
        let end = length(episode);
        if end > 0.0 {
            let from = (end - settings.credits_minutes * 60.0).max(end * 0.6);
            if let Some(start) = host::frames(&episode.id, from, end, RATE).ok().and_then(|f| credits(&f, end)) {
                segments.push(Segment { kind: SegmentKind::Outro, start_seconds: start, end_seconds: end });
            }
        }
        crate::fingerprinted(&episode.id, segments);
        if finished(&frames[i], end) {
            host::set(&format!("{DONE}:{}", episode.id), b"1");
        }
    }
    Ok(())
}

/// A failed frame read is tried again next run; an episode of unknown length has no frames to read, so it is done.
fn finished(frames: &[Frame], length: f64) -> bool {
    !frames.is_empty() || length == 0.0
}

/// The `detect` task: every season with an episode not looked at yet.
pub fn run() -> Result<(), String> {
    let settings: Settings = larafin_sdk::settings()?;
    if !settings.fingerprints {
        return Ok(());
    }
    let mut seasons: BTreeMap<String, Vec<Episode>> = BTreeMap::new();
    for episode in episodes()? {
        if let Some(season) = episode.season_id.clone() {
            seasons.entry(season).or_default().push(episode);
        }
    }
    seasons.retain(|_, list| list.len() > 1 && list.iter().any(|e| !done(&e.id)));
    let total = seasons.len().max(1) as f64;
    for (n, list) in seasons.values_mut().enumerate() {
        list.sort_by_key(|e| e.index_number.unwrap_or(i32::MAX));
        if let Err(e) = season(list, &settings) {
            host::log(LogLevel::Warn, &e);
        }
        host::progress((n + 1) as f64 * 100.0 / total);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(hashes: &[u64], luma: u8) -> Vec<Frame> {
        hashes.iter().enumerate().map(|(i, &hash)| Frame { seconds: i as f64, hash, luma }).collect()
    }

    #[test]
    fn the_shared_opening_is_found_at_its_offset() {
        let intro: Vec<u64> = (0..20).map(|i| 0x9E37_79B9_7F4A_7C15u64.rotate_left(i * 7)).collect();
        let a: Vec<u64> = [vec![1, 2, 3], intro.clone(), vec![5, 6]].concat();
        let b: Vec<u64> = [vec![u64::MAX; 8], intro, vec![0xFF00]].concat();
        let found = shared(&frames(&a, 100), &frames(&b, 100), 15).unwrap();
        assert_eq!(found, Shared { a: (3.0, 23.0) });
    }

    #[test]
    fn black_around_the_opening_is_left_out() {
        let intro: Vec<u64> = (0..20).map(|i| 0x9E37_79B9_7F4A_7C15u64.rotate_left(i * 7)).collect();
        let mut a = frames(&[vec![0x0F0F_0F0F_0F0F_0F0F, 0x3333_3333_3333_3333, 0, 0], intro.clone(), vec![0, 0, 0, 0x5555_5555_5555_5555]].concat(), 100);
        let mut b = frames(&[vec![0xF0F0_F0F0_F0F0_F0F0, 0, 0], intro, vec![0, 0, 0, 0xAAAA_AAAA_AAAA_AAAA]].concat(), 100);
        for f in a.iter_mut().chain(b.iter_mut()).filter(|f| f.hash == 0) {
            f.luma = 10;
        }
        assert_eq!(shared(&a, &b, 15).unwrap().a, (4.0, 24.0));
    }

    #[test]
    fn a_white_flash_does_not_cut_the_opening() {
        let intro: Vec<u64> = (0..30).map(|i| 0x9E37_79B9_7F4A_7C15u64.rotate_left(i * 7)).collect();
        let mut a = frames(&[vec![1, 2, 3], intro.clone(), vec![5, 6]].concat(), 100);
        let mut b = frames(&[vec![u64::MAX; 8], intro, vec![0xFF00]].concat(), 100);
        for k in 10..16 {
            (a[3 + k].hash, a[3 + k].luma) = (0x1234_5678 ^ k as u64, 250);
            (b[8 + k].hash, b[8 + k].luma) = (0x8765_4321_0000 ^ k as u64, 245);
        }
        assert_eq!(shared(&a, &b, 15).unwrap().a, (3.0, 33.0));
    }

    #[test]
    fn an_opening_with_holes_is_found() {
        let intro: Vec<u64> = (0..30).map(|i| 0x9E37_79B9_7F4A_7C15u64.rotate_left(i * 7)).collect();
        let a: Vec<u64> = [vec![1, 2, 3], intro.clone(), vec![5, 6]].concat();
        let mut b: Vec<u64> = [vec![u64::MAX; 8], intro, vec![0xFF00]].concat();
        for hole in [12, 13, 20] {
            b[hole] = 0x5555_5555_5555_5555 ^ hole as u64;
        }
        let found = shared(&frames(&a, 100), &frames(&b, 100), 15).unwrap();
        assert_eq!(found.a, (3.0, 33.0));
    }

    #[test]
    fn an_unknown_length_is_done_without_frames() {
        assert!(finished(&[], 0.0));
        assert!(!finished(&[], 1400.0));
        assert!(finished(&frames(&[1], 100), 1400.0));
    }

    #[test]
    fn dark_frames_alone_are_no_intro() {
        assert_eq!(shared(&frames(&[0; 30], 0), &frames(&[0; 30], 0), 15), None);
    }

    #[test]
    fn credits_start_where_the_picture_goes_dark() {
        let mut f = frames(&[0; 100], 120);
        f.iter_mut().skip(60).for_each(|x| x.luma = 10);
        f[80].luma = 200;
        assert_eq!(credits(&f, 100.0), Some(60.0));
        assert_eq!(credits(&frames(&[0; 100], 120), 100.0), None);
    }
}
