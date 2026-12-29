//! The verdict on a playback: when its reports say the link cannot carry the stream, the cap that follows and the restart it needs.

use std::time::{Duration, Instant};

use crate::abr;
use crate::caps::{FLOOR, HOLD, MARGIN, cap_for};
use crate::links::Links;
use crate::share::{STALLING, share_played};
use crate::watch::{SETTLE, STARTUP, Watch};

/// The reports kept per device: older ones say nothing of the link now.
const KEPT: f64 = 45.0;

/// The longest start-up (until the first frame, the position moving) tolerated before it counts as a stall: a link too slow
/// to start at all is capped after it.
const START_MAX: Duration = Duration::from_secs(30);
/// A position this far from where the reports started is movement: the playback has begun.
const MOVED: f64 = 0.2;

/// Two rebuffers in the kept reports: the link does not carry the stream, whatever share played — a player holding tens of
/// seconds of buffer rebuffers only when its link is short.
const REBUFFERS: usize = 2;

/// A cap just set on a device.
#[derive(Debug, PartialEq)]
pub struct Verdict {
    pub cap: i64,
    /// The stream cannot take the cap where it plays (a copy the server cannot encode in its codec in real time, an fMP4
    /// stream whose header fixes codec and size): the player is to start it again at its position, at the capped rate.
    pub restart: bool,
}

impl Links {
    /// A progress report of the device; the cap it set, when its playback stalls. `encoding_behind`: a transcode below real
    /// time, which `speed` lightens on its own; the link is not to blame then.
    pub fn report(&self, device: &str, position_ticks: Option<i64>, paused: bool, encoding_behind: bool) -> Option<Verdict> {
        self.report_at(device, Instant::now(), position_ticks, paused, encoding_behind)
    }

    /// `report` as of `now`.
    fn report_at(&self, device: &str, now: Instant, position_ticks: Option<i64>, paused: bool, encoding_behind: bool) -> Option<Verdict> {
        let device = &self.key(device);
        let position = position_ticks? as f64 / 1e7;
        self.devices.report(device, now, position, paused);
        let mut watches = self.watches.lock().unwrap();
        let watch = watches.entry(device.to_owned()).or_insert_with(|| Watch::new(None, now, STARTUP));
        watch.heard(now);
        watch.reports.push_back((now, position, paused));
        while watch.reports.front().is_some_and(|(at, ..)| now.duration_since(*at).as_secs_f64() > KEPT) {
            watch.reports.pop_front();
        }
        // The first movement ends the start-up: the reports still at the start before it are dropped except the last of them,
        // so the share is measured from the movement and the start-up's wait is not counted as a stall.
        if !watch.moved
            && let Some(start) = watch.reports.front().map(|&(_, pos, _)| pos)
            && (position - start).abs() > MOVED
        {
            watch.moved = true;
            let last = watch.reports.len() - 1;
            if let Some(still) = (0..last).rev().find(|&i| (watch.reports[i].1 - start).abs() <= MOVED) {
                for _ in 0..still {
                    watch.reports.pop_front();
                }
            }
        }
        if !watch.moved && now.duration_since(watch.started) < START_MAX {
            return None;
        }
        if encoding_behind || now.duration_since(watch.started) < watch.quiet {
            return None;
        }
        let rate = watch.rate?;
        // Before the stall: the player starts again while it still has something to play.
        let weight = watch.weight.map_or(rate, |weight| weight.max(rate));
        // What the next report may find gone, as this is only looked at when one comes.
        let until_next = watch.reports.iter().rev().nth(1).map_or(0.0, |(at, ..)| now.duration_since(*at).as_secs_f64());
        let dry = || {
            let reserve = self.devices.held(device)?;
            if let Some((left, link)) = self.arrival(device, now) {
                // The reserve counts the segment asked, which is not there yet: the next one would be asked.
                let there = reserve - watch.segment;
                if link < weight as f64 {
                    return (there - left - until_next < abr::COPY_RESTART_S).then_some((link, there));
                }
            }
            let link = self.devices.link_carries(device)?;
            runs_dry(weight, link, reserve, watch.segment).then_some((link, reserve))
        };
        if !watch.in_place
            && !paused
            && let Some((link, reserve)) = dry()
        {
            let cap = ((link / MARGIN) as i64).max(FLOOR);
            self.caps.lock().unwrap().insert(device.to_owned(), (cap, now));
            watch.reports.clear();
            (watch.started, watch.quiet, watch.restart) = (now, SETTLE, true);
            tracing::warn!(device, rate, link, reserve, cap, "the link does not carry the stream: started again before it stalls");
            return Some(Verdict { cap, restart: true });
        }
        let reports: Vec<(f64, f64, bool)> = watch.reports.iter().map(|&(at, pos, paused)| (now.duration_since(at).as_secs_f64(), pos, paused)).collect();
        let (share, rebuffers) = share_played(&reports)?;
        if share >= STALLING && rebuffers < REBUFFERS {
            return None;
        }
        let cap = cap_for(rate, share);
        let mut caps = self.caps.lock().unwrap();
        let held = caps.get(device).filter(|(_, at)| at.elapsed() < HOLD).map(|&(bps, _)| bps);
        let cap = held.map_or(cap, |held| held.min(cap));
        caps.insert(device.to_owned(), (cap, now));
        // The reports measured the old rate: the next verdict waits for reports at the new one.
        watch.reports.clear();
        watch.started = now;
        watch.quiet = SETTLE;
        let restart = !watch.in_place;
        watch.restart = restart;
        self.devices.stalled(device, cap);
        tracing::warn!(device, rate, share, cap, restart, "playback stalls: stream capped to the link");
        Some(Verdict { cap, restart })
    }
}

/// Whether a stream that cannot be lightened where it plays must start again now: on the link as measured, the reserve left
/// once the next segment has come would no longer cover a restart.
fn runs_dry(rate: i64, link: f64, reserve: f64, segment: f64) -> bool {
    let lost = segment * (rate as f64 / link - 1.0);
    lost > 0.0 && reserve - lost < abr::COPY_RESTART_S
}

#[cfg(test)]
mod tests;
