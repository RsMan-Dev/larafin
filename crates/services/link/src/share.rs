//! The share of real time a playback moved over its reports: the run a verdict is made on.

/// Below this share of real time over the window, the playback stalls.
pub(crate) const STALLING: f64 = 0.8;
/// Wall seconds of playback a verdict needs: clients report every 5 to 10 s.
const WINDOW: f64 = 20.0;

/// A paused stretch shorter than this is a buffering stall, not the user's pause: clients that report buffering as paused
/// (ExoPlayer, while it waits for data) pause for a few seconds at a time. Two of them in a run count as a stall.
const BUFFERING_MAX: f64 = 30.0;

/// The share of real time the playback moved over the reports, (seconds ago, media seconds, paused) oldest first: the
/// last run without a seek, if it spans the window. A pause ends the run, unless it is a buffering stall (`BUFFERING_MAX`):
/// short paused stretches, each followed by a playing report, count as the run's wall time, but only when the run holds
/// two of them; a single one is the user's pause and ends the run as before. Returns the share and the number of short
/// stretches counted (the rebuffers).
pub(crate) fn share_played(reports: &[(f64, f64, bool)]) -> Option<(f64, usize)> {
    let (last_ago, last_pos, last_paused) = *reports.last()?;
    if last_paused {
        return None;
    }
    // A seek: the media moved backwards, or further than the time passed, over the interval from report `k`.
    let seek = |k: usize| {
        let ((ago, pos, _), (next_ago, next_pos, _)) = (reports[k], reports[k + 1]);
        let (wall, moved) = (ago - next_ago, next_pos - pos);
        moved < -0.5 || moved > wall + 3.0
    };
    // Walk back over the intervals: `k` is the interval from report `k` to `k + 1`, whose state is report `k`'s.
    let mut first = reports.len() - 1;
    let mut shorts: usize = 0;
    // The playing report that ends the last short stretch counted, when it is the only one.
    let mut stretch_end = first;
    let mut k = reports.len() - 1;
    while k > 0 {
        k -= 1;
        if !reports[k].2 {
            if seek(k) {
                break;
            }
            first = k;
            continue;
        }
        // A paused stretch: its reports `s..=k` are paused, `k + 1` plays again. It counts when it has a start in the
        // reports (else its length is unknown), is short, and no seek is in it.
        let end = k + 1;
        let mut s = k;
        while s > 0 && reports[s - 1].2 {
            s -= 1;
        }
        let short = s > 0 && reports[s].0 - reports[end].0 < BUFFERING_MAX;
        if !short || (s..=k).any(&seek) {
            break;
        }
        shorts += 1;
        stretch_end = end;
        first = s;
        k = s;
    }
    // One short stretch alone is a pause of the user: the run starts after it.
    let run = if shorts == 1 { stretch_end } else { first };
    let wall = reports[run].0 - last_ago;
    (wall >= WINDOW).then(|| (((last_pos - reports[run].1) / wall).clamp(0.0, 1.0), shorts))
}

#[cfg(test)]
mod tests {
    use super::*;


    /// Reports every `step` seconds over `span` seconds, the position moving `speed` seconds per second.
    fn reports(span: f64, step: f64, speed: f64) -> Vec<(f64, f64, bool)> {
        let n = (span / step) as usize;
        (0..=n).map(|i| (span - i as f64 * step, 100.0 + i as f64 * step * speed, false)).collect()
    }

    #[test]
    fn a_smooth_playback_plays_in_real_time() {
        assert_eq!(share_played(&reports(30.0, 10.0, 1.0)).map(|(s, _)| s), Some(1.0));
    }

    #[test]
    fn a_stalling_playback_plays_its_share() {
        let share = share_played(&reports(30.0, 10.0, 0.6)).map(|(s, _)| s).unwrap();
        assert!((share - 0.6).abs() < 1e-9);
    }

    #[test]
    fn too_short_a_run_gives_no_verdict() {
        assert_eq!(share_played(&reports(10.0, 5.0, 0.2)).map(|(s, _)| s), None);
    }

    #[test]
    fn a_pause_ends_the_run() {
        let mut r = reports(40.0, 10.0, 0.5);
        r[1].2 = true;
        // Only the 20 s after the paused report count.
        let share = share_played(&r).map(|(s, _)| s).unwrap();
        assert!((share - 0.5).abs() < 1e-9);
        r[2].2 = true;
        assert_eq!(share_played(&r).map(|(s, _)| s), None);
    }

    #[test]
    fn a_seek_ends_the_run() {
        let mut r = reports(40.0, 10.0, 0.5);
        for report in &mut r[2..] {
            report.1 += 600.0;
        }
        let share = share_played(&r).map(|(s, _)| s).unwrap();
        assert!((share - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_paused_player_gives_no_verdict() {
        let mut r = reports(30.0, 10.0, 0.0);
        r.last_mut().unwrap().2 = true;
        assert_eq!(share_played(&r).map(|(s, _)| s), None);
    }

    /// Reports at the times `points` (seconds from the start, media seconds, paused) of a playback `span` seconds long.
    fn timed(span: f64, points: &[(f64, f64, bool)]) -> Vec<(f64, f64, bool)> {
        points.iter().map(|&(t, pos, paused)| (span - t, pos, paused)).collect()
    }

    #[test]
    fn buffering_shown_as_pauses_is_a_stall() {
        // Paused 8 s, then a second of playing, every 9 s: the playback moves one second in nine. Reports at each change.
        let mut points = Vec::new();
        for i in 0..4 {
            points.push((9.0 * i as f64, i as f64, true));
            points.push((9.0 * i as f64 + 8.0, i as f64, false));
        }
        points.push((36.0, 4.0, true));
        points.push((40.0, 4.0, false));
        let share = share_played(&timed(40.0, &points)).map(|(s, _)| s).unwrap();
        assert!(share < 0.3, "share {share}");
    }

    #[test]
    fn one_pause_in_a_normal_playback_is_not_a_stall() {
        // Playing at speed 1, paused from 10 s to 20 s, then playing again.
        let points = [(0.0, 0.0, false), (10.0, 10.0, true), (20.0, 10.0, false), (30.0, 20.0, false), (40.0, 30.0, false)];
        let share = share_played(&timed(40.0, &points)).map(|(s, _)| s);
        assert!(share.is_none_or(|s| s >= 0.8), "share {share:?}");
    }

    #[test]
    fn a_long_pause_is_not_a_stall() {
        // Playing, paused from 10 s to 70 s (60 s), then playing at speed 1.
        let points = [(0.0, 0.0, false), (10.0, 10.0, true), (70.0, 10.0, false), (80.0, 20.0, false), (90.0, 30.0, false), (100.0, 40.0, false)];
        let share = share_played(&timed(100.0, &points)).map(|(s, _)| s);
        assert!(share.is_none_or(|s| s >= 0.8), "share {share:?}");
    }
}
