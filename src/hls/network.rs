//! The link a stream crosses: a playback that falls behind real time while it plays says its link is slower than the
//! stream. What came through, less a 30 % margin, caps the device's streams: the next ones at once (PlaybackInfo), and a
//! transcoded stream of its own on its next segment, where its playlist allows another plan.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// The share of the measured rate a stream may take: the 30 % left absorb the link's swings.
const MARGIN: f64 = 1.3;
/// Below this share of real time over the window, the playback stalls.
const STALLING: f64 = 0.8;
/// Wall seconds of playback a verdict needs: clients report every 5 to 10 s.
const WINDOW: f64 = 20.0;
/// The reports kept per device: older ones say nothing of the link now.
const KEPT: f64 = 45.0;
/// The first seconds load the player's buffer: no verdict before.
const STARTUP: Duration = Duration::from_secs(15);
/// How long a cap holds without a new stall: the link may have been a passing slowdown.
const HOLD: Duration = Duration::from_secs(3 * 3600);
/// Never below this: a stream stays watchable, if blurred.
const FLOOR: i64 = 700_000;
/// A playback that did not move at all says its link is slower than the stream, not by how much: this share is assumed.
const UNKNOWN_SHARE: f64 = 0.3;

struct Watch {
    /// The bitrate the device's stream runs at, as last decided for it.
    rate: Option<i64>,
    started: Instant,
    /// (wall time, media seconds, paused) of its last reports.
    reports: VecDeque<(Instant, f64, bool)>,
}

static WATCHES: LazyLock<Mutex<HashMap<String, Watch>>> = LazyLock::new(Default::default);
static CAPS: LazyLock<Mutex<HashMap<String, (i64, Instant)>>> = LazyLock::new(Default::default);

/// The device's cap, in bits per second, while it holds.
pub fn cap(device: &str) -> Option<i64> {
    let mut caps = CAPS.lock().unwrap();
    match caps.get(device) {
        Some(&(bps, at)) if at.elapsed() < HOLD => Some(bps),
        Some(_) => {
            caps.remove(device);
            None
        }
        None => None,
    }
}

/// `max` lowered to the device's cap, when it has one.
pub fn capped(device: &str, max: Option<i64>) -> Option<i64> {
    match (cap(device), max) {
        (Some(cap), Some(max)) => Some(cap.min(max)),
        (cap, max) => cap.or(max),
    }
}

/// A playback starts on the device at `rate` bits per second: its reports are measured from now.
pub fn started(device: &str, rate: Option<i64>) {
    WATCHES.lock().unwrap().insert(device.to_owned(), Watch { rate, started: Instant::now(), reports: VecDeque::new() });
}

/// The device's stream changed rate in place (a transcode taking its cap): the reports before measured the old one.
pub fn rate_changed(device: &str, rate: i64) {
    if let Some(watch) = WATCHES.lock().unwrap().get_mut(device)
        && watch.rate != Some(rate)
    {
        watch.rate = Some(rate);
        watch.reports.clear();
    }
}

/// The device stopped playing.
pub fn stopped(device: &str) {
    WATCHES.lock().unwrap().remove(device);
}

/// A progress report of the device; the cap it set, when its playback stalls. `encoding_behind`: a transcode below real
/// time, which `speed` lightens on its own; the link is not to blame then.
pub fn report(device: &str, position_ticks: Option<i64>, paused: bool, encoding_behind: bool) -> Option<i64> {
    let now = Instant::now();
    let position = position_ticks? as f64 / 1e7;
    let mut watches = WATCHES.lock().unwrap();
    let watch = watches.entry(device.to_owned()).or_insert_with(|| Watch { rate: None, started: now, reports: VecDeque::new() });
    watch.reports.push_back((now, position, paused));
    while watch.reports.front().is_some_and(|(at, ..)| now.duration_since(*at).as_secs_f64() > KEPT) {
        watch.reports.pop_front();
    }
    if encoding_behind || now.duration_since(watch.started) < STARTUP {
        return None;
    }
    let rate = watch.rate?;
    let reports: Vec<(f64, f64, bool)> = watch.reports.iter().map(|&(at, pos, paused)| (now.duration_since(at).as_secs_f64(), pos, paused)).collect();
    let share = share_played(&reports)?;
    if share >= STALLING {
        return None;
    }
    let cap = cap_for(rate, share);
    let mut caps = CAPS.lock().unwrap();
    let held = caps.get(device).filter(|(_, at)| at.elapsed() < HOLD).map(|&(bps, _)| bps);
    let cap = held.map_or(cap, |held| held.min(cap));
    caps.insert(device.to_owned(), (cap, now));
    // The reports measured the old rate: the next verdict waits for reports at the new one.
    watch.reports.clear();
    watch.started = now;
    tracing::warn!(device, rate, share, cap, "playback stalls: stream capped to the link");
    Some(cap)
}

/// The share of real time the playback moved over the reports, (seconds ago, media seconds, paused) oldest first: the
/// last run without a pause nor a seek, if it spans the window.
fn share_played(reports: &[(f64, f64, bool)]) -> Option<f64> {
    let (last_ago, last_pos, last_paused) = *reports.last()?;
    if last_paused {
        return None;
    }
    let mut first = (last_ago, last_pos);
    for pair in reports.windows(2).rev() {
        let ((ago, pos, paused), (next_ago, next_pos, _)) = (pair[0], pair[1]);
        let wall = ago - next_ago;
        let moved = next_pos - pos;
        // A pause, or a seek (backwards, or further than the time passed), ends the run.
        if paused || moved < -0.5 || moved > wall + 3.0 {
            break;
        }
        first = (ago, pos);
    }
    let wall = first.0 - last_ago;
    (wall >= WINDOW).then(|| ((last_pos - first.1) / wall).clamp(0.0, 1.0))
}

/// What came through (`rate` times the share played; an assumed share when nothing moved), less the margin.
fn cap_for(rate: i64, share: f64) -> i64 {
    let came = rate as f64 * share.max(UNKNOWN_SHARE);
    ((came / MARGIN) as i64).max(FLOOR)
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
        assert_eq!(share_played(&reports(30.0, 10.0, 1.0)), Some(1.0));
    }

    #[test]
    fn a_stalling_playback_plays_its_share() {
        let share = share_played(&reports(30.0, 10.0, 0.6)).unwrap();
        assert!((share - 0.6).abs() < 1e-9);
    }

    #[test]
    fn too_short_a_run_gives_no_verdict() {
        assert_eq!(share_played(&reports(10.0, 5.0, 0.2)), None);
    }

    #[test]
    fn a_pause_ends_the_run() {
        let mut r = reports(40.0, 10.0, 0.5);
        r[1].2 = true;
        // Only the 20 s after the paused report count.
        let share = share_played(&r).unwrap();
        assert!((share - 0.5).abs() < 1e-9);
        r[2].2 = true;
        assert_eq!(share_played(&r), None);
    }

    #[test]
    fn a_seek_ends_the_run() {
        let mut r = reports(40.0, 10.0, 0.5);
        for report in &mut r[2..] {
            report.1 += 600.0;
        }
        let share = share_played(&r).unwrap();
        assert!((share - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_paused_player_gives_no_verdict() {
        let mut r = reports(30.0, 10.0, 0.0);
        r.last_mut().unwrap().2 = true;
        assert_eq!(share_played(&r), None);
    }

    #[test]
    fn the_cap_keeps_a_30_percent_margin() {
        // 16 Mbit/s played at 0.65 of real time: about 10.4 Mbit/s came through, 8 Mbit/s are left with the margin.
        assert_eq!(cap_for(16_000_000, 0.65), 8_000_000);
        // Nothing moved: a third of the stream is assumed.
        assert_eq!(cap_for(16_000_000, 0.0), (16_000_000.0 * 0.3 / 1.3) as i64);
        assert_eq!(cap_for(1_000_000, 0.1), FLOOR);
    }

    #[test]
    fn a_stall_caps_the_device_and_capped_lowers_its_max() {
        let device = "test-device-stall";
        started(device, Some(16_000_000));
        // Backdate the watch past the start-up and feed it a stalling run.
        {
            let mut watches = WATCHES.lock().unwrap();
            let watch = watches.get_mut(device).unwrap();
            let now = Instant::now();
            watch.started = now - Duration::from_secs(60);
            for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
                watch.reports.push_back((now - Duration::from_secs(ago), 100.0 + i as f64 * 5.0, false));
            }
        }
        let cap = report(device, Some((115.0 * 1e7) as i64), false, false).unwrap();
        // The report comes a few microseconds after the backdated ones: the share is a hair under one half.
        assert!((cap - cap_for(16_000_000, 0.5)).abs() < 1_000);
        assert_eq!(capped(device, Some(120_000_000)), Some(cap));
        assert_eq!(capped(device, Some(1_000_000)), Some(1_000_000));
        // A transcode below real time is not the link's fault.
        started(device, Some(16_000_000));
        assert_eq!(report(device, Some(0), false, true), None);
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }
}
