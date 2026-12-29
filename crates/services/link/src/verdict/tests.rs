use super::*;

#[test]
fn a_stream_starts_again_while_it_still_has_something_to_play() {
    // 6 s segments of 8 Mbit/s on a link of 2: each takes 24 s, and 18 s of the reserve.
    assert!(!runs_dry(8_000_000, 2e6, 50.0, 6.0) && !runs_dry(8_000_000, 2e6, 24.0, 6.0));
    assert!(runs_dry(8_000_000, 2e6, 23.9, 6.0));
    assert!(!runs_dry(8_000_000, 8e6, 1.0, 6.0), "a link that carries it is left alone, whatever the reserve");
}

#[test]
fn a_stall_caps_the_device_and_capped_lowers_its_max() {
    let links = Links::default();
    let device = "test-device-stall";
    links.started(device, Some(16_000_000), None, false);
    // Backdate the watch past the start-up and feed it a stalling run.
    {
        let mut watches = links.watches.lock().unwrap();
        let watch = watches.get_mut(device).unwrap();
        let now = Instant::now();
        watch.started = now - Duration::from_secs(60);
        for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
            watch.reports.push_back((now - Duration::from_secs(ago), 100.0 + i as f64 * 5.0, false));
        }
    }
    let cap = links.report(device, Some((115.0 * 1e7) as i64), false, false).unwrap().cap;
    // The report comes a few microseconds after the backdated ones: the share is a hair under one half.
    assert!((cap - cap_for(16_000_000, 0.5)).abs() < 1_000);
    assert_eq!(links.capped(device, Some(120_000_000)), Some(cap));
    assert_eq!(links.capped(device, Some(1_000_000)), Some(1_000_000));
    // A transcode below real time is not the link's fault.
    links.started(device, Some(16_000_000), None, false);
    assert_eq!(links.report(device, Some(0), false, true), None);
}

#[test]
fn a_report_without_a_position_says_nothing() {
    assert_eq!(Links::default().report("test-device-no-position", None, false, false), None);
}

/// A watch backdated past its quiet time, fed a run at half real time.
fn stall(links: &Links, device: &str) {
    let mut watches = links.watches.lock().unwrap();
    let watch = watches.get_mut(device).unwrap();
    let now = Instant::now();
    watch.started = now - Duration::from_secs(120);
    for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
        watch.reports.push_back((now - Duration::from_secs(ago), 100.0 + i as f64 * 5.0, false));
    }
}

#[test]
fn a_playback_without_playback_info_is_measured_from_its_segments() {
    let links = Links::default();
    let device = "test-device-restart";
    // Reports before any segment: the server restarted mid-playback, the rate is unknown.
    assert_eq!(links.report(device, Some(0), false, false), None);
    links.serving(device, 16_000_000, false);
    stall(&links, device);
    // A stream that cannot take the cap in place asks the player to start again.
    assert_eq!(links.report(device, Some((115.0 * 1e7) as i64), false, false).map(|v| v.restart), Some(true));
}

#[test]
fn a_cap_settles_before_the_next_verdict() {
    let links = Links::default();
    let device = "test-device-settle";
    links.started(device, Some(16_000_000), None, false);
    stall(&links, device);
    let first = links.report(device, Some((115.0 * 1e7) as i64), false, false).unwrap().cap;
    // The segments buffered at the old rate still stall the player: no second, lower cap yet.
    {
        let mut watches = links.watches.lock().unwrap();
        let watch = watches.get_mut(device).unwrap();
        let now = Instant::now();
        watch.started = now - Duration::from_secs(40);
        for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
            watch.reports.push_back((now - Duration::from_secs(ago), 200.0 + i as f64 * 2.0, false));
        }
    }
    assert_eq!(links.report(device, Some((205.0 * 1e7) as i64), false, false), None);
    assert_eq!(links.cap(device), Some(first));
}

/// A stream capped with a restart: the player starts it again at the capped rate, as a new playback.
fn restarted_by_a_cap(links: &Links, device: &str) {
    links.started(device, Some(16_000_000), None, false);
    links.serving(device, 16_000_000, false);
    stall(links, device);
    let verdict = links.report(device, Some((115.0 * 1e7) as i64), false, false).unwrap();
    assert!(verdict.restart);
}

/// The restarted playback's first report, then a run of reports at share 0.76 of real time over its last 30 s. Its
/// `started` is backdated by `started_ago` seconds when given (else its first report sets it).
fn restarted_run(links: &Links, device: &str, started_ago: Option<u64>) -> Option<Verdict> {
    assert_eq!(links.report(device, Some(0), false, false), None);
    let mut watches = links.watches.lock().unwrap();
    let watch = watches.get_mut(device).unwrap();
    let now = Instant::now();
    if let Some(ago) = started_ago {
        watch.started = now - Duration::from_secs(ago);
    }
    watch.reports.clear();
    for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
        watch.reports.push_back((now - Duration::from_secs(ago), 100.0 + i as f64 * 7.6, false));
    }
    drop(watches);
    links.report(device, Some((122.8 * 1e7) as i64), false, false)
}

#[test]
fn a_restarted_playback_settles_for_60_seconds_from_its_first_report() {
    let links = Links::default();
    let device = "test-device-restart-settle";
    restarted_by_a_cap(&links, device);
    // The player's new PlaybackInfo, at the capped rate: its first report, then 0.76 of real time, all within the settle.
    links.started(device, Some(4_046_229), None, false);
    assert_eq!(restarted_run(&links, device, None), None);
}

#[test]
fn a_restarted_playback_with_a_real_stall_gets_a_verdict_after_the_settle() {
    let links = Links::default();
    let device = "test-device-restart-stall";
    restarted_by_a_cap(&links, device);
    links.started(device, Some(4_046_229), None, false);
    // The settle is counted from the first report: 61 s later, the same 0.76 run is past it and a verdict is due.
    assert_eq!(restarted_run(&links, device, Some(61)).map(|v| v.cap < 4_046_229), Some(true));
}

#[test]
fn a_restart_survives_the_player_stopping_the_old_stream() {
    let links = Links::default();
    let device = "test-device-restart-stop";
    restarted_by_a_cap(&links, device);
    links.stopped(device);
    links.started(device, Some(4_046_229), None, false);
    assert_eq!(restarted_run(&links, device, None), None);
}

/// A direct watch at 3.5 Mbit/s fed the reports `points` (seconds from its start, media seconds, paused): the first
/// verdict's (seconds, restart).
fn first_verdict(points: &[(u64, f64, bool)]) -> Option<(u64, bool)> {
    let links = Links::default();
    let device = "test-device-first-verdict";
    let t0 = Instant::now();
    links.started(device, Some(3_500_000), None, true);
    links.watches.lock().unwrap().get_mut(device).unwrap().started = t0;
    points.iter().find_map(|&(secs, pos, paused)| {
        let at = t0 + Duration::from_secs(secs);
        links.report_at(device, at, Some((pos * 1e7) as i64), paused, false).map(|v| (secs, v.restart))
    })
}

#[test]
fn two_rebuffers_are_a_stall_whatever_the_share() {
    // Playing 0-10 s, paused 10-13 s, playing 13-27 s, paused 27-32 s, playing 32-42 s: 34 s played of 42, share 0.81.
    let points = [(0, 0.0, false), (10, 10.0, true), (13, 10.0, false), (23, 20.0, false), (27, 24.0, true), (32, 24.0, false), (42, 34.0, false)];
    let (at, restart) = first_verdict(&points).expect("a verdict");
    assert!(at <= 42 && restart, "verdict at {at} s, restart {restart}");
    // The same playing without the report at 32 s: its only verdict is the one at 42 s, on a share above STALLING, so
    // only the rebuffers make it a stall.
    let without_32 = [(0, 0.0, false), (10, 10.0, true), (13, 10.0, false), (23, 20.0, false), (27, 24.0, true), (42, 34.0, false)];
    assert_eq!(first_verdict(&without_32), Some((42, true)));
}

#[test]
fn a_direct_stream_that_stalls_restarts() {
    let links = Links::default();
    let device = "test-device-direct-stall";
    links.started(device, Some(16_000_000), Some(16_000_000), true);
    stall(&links, device);
    assert_eq!(links.report(device, Some((115.0 * 1e7) as i64), false, false).map(|v| v.restart), Some(true));
}

#[test]
fn a_start_up_is_not_a_stall() {
    let links = Links::default();
    let device = "test-device-start-up";
    let t0 = Instant::now();
    let at = |secs: u64| t0 + Duration::from_secs(secs);
    links.started(device, Some(16_000_000), None, false);
    links.watches.lock().unwrap().get_mut(device).unwrap().started = t0;
    // Position 0 for the first 10 s (the first frame loading, IsPaused false), then playing at speed 1 for 30 s.
    let mut verdicts = 0;
    for secs in (0..=40u64).step_by(2) {
        let pos = (secs as f64 - 10.0).max(0.0);
        if links.report_at(device, at(secs), Some((pos * 1e7) as i64), false, false).is_some() {
            verdicts += 1;
        }
    }
    assert_eq!(verdicts, 0, "a start-up that then plays is no stall");
}

#[test]
fn a_start_that_never_moves_is_a_stall() {
    let links = Links::default();
    let device = "test-device-start-stuck";
    let t0 = Instant::now();
    let at = |secs: u64| t0 + Duration::from_secs(secs);
    links.started(device, Some(16_000_000), None, false);
    links.watches.lock().unwrap().get_mut(device).unwrap().started = t0;
    // Position 0 every 2 s for 40 s: the first verdict comes once START_MAX (30 s) has passed.
    let stalled_at = (0..=40u64)
        .step_by(2)
        .find(|&secs| links.report_at(device, at(secs), Some(0), false, false).is_some());
    assert_eq!(stalled_at, Some(START_MAX.as_secs()), "the first verdict at START_MAX");
}
