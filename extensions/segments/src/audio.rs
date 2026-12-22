//! Intros and credits by sound: episodes of a season share their theme music at the same offset, so the Chromaprint
//! fingerprints of their openings and last minutes (from the host, audio only) are compared, and the longest stretch
//! that matches at a steady offset is the segment. Decoding audio costs a fraction of decoding 4K video.

use larafin_sdk::{Segment, SegmentKind, host};

use crate::video::{Episode, Settings, length};

/// Seconds one fingerprint point covers: Chromaprint steps 4 096 / 3 samples at 11 025 Hz.
pub const POINT: f64 = 4096.0 / 3.0 / 11_025.0;
/// Seconds from a clip's start to its first point: the lag of ffmpeg's Chromaprint muxer, measured: 30 s, 60 s and 90 s of
/// audio make 221, 463 and 705 points, and a sound at 5 s first shows at point 19.
const LEAD: f64 = 21.5 * POINT;
/// Points of one value in a row that count as silence (about a second): silence fingerprints to one constant, not to 0.
const QUIET_RUN: usize = 8;
/// Bits two points may differ by and still be the same sound: 6 of 32, as Intro Skipper and den-remux use.
const SAME_BITS: u32 = 6;
/// A shared stretch may skip this long without a match: 3.5 s, as Intro Skipper and den-remux use.
const GAP: f64 = 3.5;
/// Longest intro: 2 minutes, as Intro Skipper and jellyfin-plugin-media-analyzer use (shortest: the setting, 15 s).
const INTRO_MAX: f64 = 120.0;
/// Share of the runtime the intro is searched in: den-remux's 25 %, and the setting's minutes at most.
const INTRO_SHARE: f64 = 0.25;
/// Shortest credits: as the frame path asks.
const CREDITS_MIN: f64 = 20.0;

/// A stretch of one fingerprint that another repeats, in seconds from its first point.
#[derive(Debug, PartialEq)]
pub struct Shared {
    pub start: f64,
    pub end: f64,
}

/// The longest stretch of `a` that `b` repeats at one offset: points `SAME_BITS` or fewer bits apart, holes of up to `GAP`
/// (fast music changes between two encodes), at least half of its points matching, lasting `min`..=`max` seconds.
/// Silent points match nothing.
pub fn shared(a: &[u32], b: &[u32], min: f64, max: f64) -> Option<Shared> {
    let gap = (GAP / POINT).ceil() as usize;
    let (quiet_a, quiet_b) = (quiet(a), quiet(b));
    let (n, m) = (a.len() as isize, b.len() as isize);
    let mut best: Option<(usize, usize)> = None;
    for shift in (1 - n)..m {
        let (lo, hi) = ((-shift).max(0) as usize, (m - shift).min(n) as usize);
        let mut run: Option<(usize, usize, usize)> = None; // first point, last matching point, matches
        for i in lo..hi {
            let j = (i as isize + shift) as usize;
            if quiet_a[i] || quiet_b[j] || (a[i] ^ b[j]).count_ones() > SAME_BITS {
                continue;
            }
            run = match run {
                Some((first, last, hits)) if i - last <= gap => Some((first, i, hits + 1)),
                done => {
                    take(&mut best, done, min, max);
                    Some((i, i, 1))
                }
            };
        }
        take(&mut best, run, min, max);
    }
    let (first, last) = best?;
    Some(Shared {
        start: first as f64 * POINT,
        end: (last + 1) as f64 * POINT,
    })
}

/// The points that are silence: a run of `QUIET_RUN` or more equal points, which real sound does not give.
fn quiet(points: &[u32]) -> Vec<bool> {
    let mut mask = vec![false; points.len()];
    let mut start = 0;
    for i in 1..=points.len() {
        if i == points.len() || points[i] != points[start] {
            if i - start >= QUIET_RUN {
                mask[start..i].fill(true);
            }
            start = i;
        }
    }
    mask
}

/// Keeps a run when it is long enough, not too long, mostly matching, and longer than the best so far.
fn take(best: &mut Option<(usize, usize)>, run: Option<(usize, usize, usize)>, min: f64, max: f64) {
    let Some((first, last, hits)) = run else {
        return;
    };
    let points = last - first + 1;
    let seconds = points as f64 * POINT;
    if hits * 2 < points || seconds < min || seconds > max {
        return;
    }
    if best.is_none_or(|(f, l)| last - first > l - f) {
        *best = Some((first, last));
    }
}

/// The fingerprints of one episode: its opening from 0, and its last minutes from `tail_from`.
pub struct Clips {
    intro: Vec<u32>,
    tail: Vec<u32>,
    tail_from: f64,
}

fn clips(episode: &Episode, settings: &Settings) -> Option<Clips> {
    let end = length(episode);
    if end <= 0.0 {
        return None;
    }
    let intro_end = (settings.intro_minutes * 60.0).min(end * INTRO_SHARE);
    let tail_from = (end - settings.credits_minutes * 60.0).max(end * 0.6);
    let intro = host::audio_fingerprint(&episode.id, 0.0, intro_end).ok()?;
    let tail = host::audio_fingerprint(&episode.id, tail_from, end).ok()?;
    Some(Clips {
        intro,
        tail,
        tail_from,
    })
}

/// The segments found by sound for each episode of a season: `None` where an episode has no readable audio, so the
/// caller can fall back to the frames. Neighbours within two episodes are compared, as the frames path does.
pub fn season(episodes: &[Episode], settings: &Settings) -> Vec<Option<Vec<Segment>>> {
    let clips: Vec<Option<Clips>> = episodes.iter().map(|e| clips(e, settings)).collect();
    let min_intro = settings.min_intro_seconds;
    (0..episodes.len())
        .map(|i| {
            let own = clips[i].as_ref()?;
            let neighbours: Vec<&Clips> = [i + 1, i.wrapping_sub(1), i + 2, i.wrapping_sub(2)]
                .into_iter()
                .filter_map(|j| clips.get(j)?.as_ref())
                .collect();
            let longest = |found: Vec<Shared>| {
                found
                    .into_iter()
                    .max_by(|x, y| (x.end - x.start).total_cmp(&(y.end - y.start)))
            };
            let intro = longest(
                neighbours
                    .iter()
                    .filter_map(|b| shared(&own.intro, &b.intro, min_intro, INTRO_MAX))
                    .collect(),
            );
            let credits = longest(
                neighbours
                    .iter()
                    .filter_map(|b| shared(&own.tail, &b.tail, CREDITS_MIN, f64::INFINITY))
                    .collect(),
            );
            let mut segments: Vec<Segment> = Vec::new();
            if let Some(s) = intro {
                segments.push(Segment {
                    kind: SegmentKind::Intro,
                    start_seconds: LEAD + s.start,
                    end_seconds: LEAD + s.end,
                });
            }
            let end = length(&episodes[i]);
            if let Some(s) = credits {
                segments.push(Segment {
                    kind: SegmentKind::Outro,
                    start_seconds: own.tail_from + LEAD + s.start,
                    end_seconds: end,
                });
            }
            Some(segments)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points of a song: a hash of the seed and the position, so two songs share no point but by chance.
    fn song(n: usize, seed: u32) -> Vec<u32> {
        (0..n as u64)
            .map(|i| {
                let mut x = ((u64::from(seed) << 32) | i).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                x ^= x >> 29;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                (x ^ (x >> 32)) as u32
            })
            .collect()
    }

    /// Seconds to points, rounded up: the tests state lengths in seconds.
    fn points(seconds: f64) -> usize {
        (seconds / POINT).round() as usize
    }

    #[test]
    fn the_shared_opening_is_found_at_its_offset() {
        let intro = song(points(30.0), 3);
        let a = [song(points(5.0), 7), intro.clone(), song(points(10.0), 11)].concat();
        let b = [song(points(12.0), 13), intro.clone(), song(points(4.0), 17)].concat();
        let found = shared(&a, &b, 15.0, 120.0).unwrap();
        assert!((found.start - 5.0).abs() < POINT, "{found:?}");
        assert!((found.end - 35.0).abs() < POINT, "{found:?}");
    }

    #[test]
    fn no_shared_run_means_no_segment() {
        let a = song(points(200.0), 3);
        let b = song(points(200.0), 19);
        assert_eq!(shared(&a, &b, 15.0, 120.0), None);
    }

    #[test]
    fn a_gap_within_the_tolerance_joins_the_run_and_a_longer_one_splits_it() {
        let a = song(points(20.0), 5);
        let mut b = a.clone();
        // Two bad points inside the run: within 3.5 s, so the run stays whole.
        for hole in [points(8.0), points(9.0)] {
            b[hole] = !b[hole];
        }
        let found = shared(&a, &b, 15.0, 120.0).unwrap();
        assert!(
            (found.end - found.start - 20.0).abs() < 2.0 * POINT,
            "{found:?}"
        );
        // A bad stretch of 6 s (longer than 3.5 s) splits the run into 7 s and 7 s: each is too short, so nothing is found.
        let mut split = a.clone();
        for k in 0..points(6.0) {
            split[points(7.0) + k] = !split[points(7.0) + k];
        }
        assert_eq!(shared(&split, &b, 15.0, 120.0), None);
    }

    #[test]
    fn too_short_and_too_long_runs_are_rejected() {
        let short = song(points(10.0), 3);
        let short_a = [song(points(3.0), 7), short.clone(), song(points(3.0), 11)].concat();
        let short_b = [song(points(3.0), 13), short, song(points(3.0), 17)].concat();
        assert_eq!(shared(&short_a, &short_b, 15.0, 120.0), None);
        let long = song(points(150.0), 23);
        assert_eq!(shared(&long, &long, 15.0, 120.0), None);
    }

    #[test]
    fn silence_matches_nothing() {
        // Silence fingerprints to one value (0x256d_f977 with ffmpeg's muxer): two silent minutes must not match.
        let silent = vec![0x256d_f977u32; points(60.0)];
        assert_eq!(shared(&silent, &silent, 15.0, 120.0), None);
        // A silent lead-in is not a shared intro, but the music after it still is.
        let intro = song(points(30.0), 3);
        let a = [silent.clone(), intro.clone()].concat();
        let b = [vec![0x256d_f977u32; points(4.0)], intro].concat();
        let found = shared(&a, &b, 15.0, 120.0).unwrap();
        assert!((found.start - 60.0).abs() < POINT, "{found:?}");
    }
}
