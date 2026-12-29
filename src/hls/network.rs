//! The link a stream crosses: a playback that falls behind real time while it plays says its link is slower than the
//! stream. What came through, less a 30 % margin, caps the device's streams: the next ones at once (PlaybackInfo), and
//! the one it plays on its next segment, a copy in MPEG-TS turning into a transcode cut on the same key frames. The
//! stream's rate is learnt from PlaybackInfo, else from the segments served. Between those caps, `abr` picks the rung
//! each stream runs at from the player's reserve and the throughput of its segments (`limit`).

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use crate::config::transcoding::Transcoding;
use std::time::{Duration, Instant};

use super::abr;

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
/// The longest start-up (until the first frame, the position moving) tolerated before it counts as a stall: a link too slow
/// to start at all is capped after it.
const START_MAX: Duration = Duration::from_secs(30);
/// A position this far from where the reports started is movement: the playback has begun.
const MOVED: f64 = 0.2;
/// After a cap, the segments the player holds still come at the old rate: the next verdict waits for the new ones.
const SETTLE: Duration = Duration::from_secs(60);
/// How long a cap holds without a new stall: the link may have been a passing slowdown.
const HOLD: Duration = Duration::from_secs(3 * 3600);
/// Never below this: a stream stays watchable, if blurred.
const FLOOR: i64 = 700_000;
/// A playback that did not move at all says its link is slower than the stream, not by how much: this share is assumed.
const UNKNOWN_SHARE: f64 = 0.3;
/// A paused stretch shorter than this is a buffering stall, not the user's pause: clients that report buffering as paused
/// (ExoPlayer, while it waits for data) pause for a few seconds at a time. Two of them in a run count as a stall.
const BUFFERING_MAX: f64 = 30.0;
/// Two rebuffers in the kept reports: the link does not carry the stream, whatever share played — a player holding tens of
/// seconds of buffer rebuffers only when its link is short.
const REBUFFERS: usize = 2;
struct Watch {
    /// The bitrate the device's stream runs at, as last decided for it.
    rate: Option<i64>,
    /// The bitrate of the source as a whole (total, bits per second), when PlaybackInfo knew it.
    source: Option<i64>,
    /// The stream plays the source as stored (no transcode): a stall restarts it, and `back_direct` can bring it back.
    direct: bool,
    /// Since when the link has carried the source's rate, for a transcoded stream (`check_direct`).
    above_since: Option<Instant>,
    /// The link has carried the source's rate long enough: the device's stream is to start again as stored
    /// (`back_to_direct`).
    back_direct: bool,
    started: Instant,
    /// How long after `started` the reports say nothing: the player's buffer loading, or a cap settling.
    quiet: Duration,
    /// Whether the stream can take a cap on its next segment; else the player must start it again (`Verdict::restart`).
    in_place: bool,
    /// The seconds of its segments.
    segment: f64,
    /// The rate of the last segment sent, bits per second: a film's scenes weigh several times its average.
    weight: Option<i64>,
    /// The last verdict made the player start the stream again: the playback that follows settles like a cap does, from
    /// its first report or segment (`awaiting`), not from the cap, whatever the device's history.
    restart: bool,
    /// `started` is yet to be set by the first report or segment of a restarted stream.
    awaiting: bool,
    /// The position has moved since the reports started: the start-up is over. Until then, no verdict within `START_MAX`.
    moved: bool,
    /// (wall time, media seconds, paused) of its last reports.
    reports: VecDeque<(Instant, f64, bool)>,
}

impl Watch {
    fn new(rate: Option<i64>, started: Instant, quiet: Duration) -> Self {
        Self {
            rate,
            source: None,
            direct: false,
            above_since: None,
            back_direct: false,
            started,
            quiet,
            in_place: true,
            segment: super::SEGMENT_SECONDS as f64,
            weight: None,
            restart: false,
            awaiting: false,
            moved: false,
            reports: VecDeque::new(),
        }
    }

    /// The first report or segment of a restarted stream: its quiet time counts from now.
    fn heard(&mut self, now: Instant) {
        if self.awaiting {
            self.started = now;
            self.awaiting = false;
        }
    }
}

static WATCHES: LazyLock<Mutex<HashMap<String, Watch>>> = LazyLock::new(Default::default);
/// Device ids a client also goes by, to the id of its signed-in device: Jellyfin for Android TV signs in as one id and
/// asks PlaybackInfo (so its stream URLs) under another, derived from the user.
static ALIASES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
/// Play sessions whose stream must end: the player, failing on its next segment, starts again from PlaybackInfo.
static ENDED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// `id` names the signed-in device `device` (`ALIASES`).
pub fn alias(id: &str, device: &str) {
    if id != device {
        ALIASES.lock().unwrap().insert(id.to_owned(), device.to_owned());
    }
}

/// The signed-in device `id` names.
fn key(id: &str) -> String {
    ALIASES.lock().unwrap().get(id).cloned().unwrap_or_else(|| id.to_owned())
}

/// The signed-in device `id` names, as the device-keyed state (caps, watches, stored profiles) is kept.
pub fn resolved(id: &str) -> String {
    key(id)
}

/// The play session's stream is to end: its segments fail from now on, so the player starts it again (a native client
/// asks PlaybackInfo again on a player error, at its position and with its tracks), at the device's cap.
pub fn end(play_session: &str) {
    let mut ended = ENDED.lock().unwrap();
    ended.retain(|_, at| at.elapsed() < HOLD);
    ended.insert(play_session.to_owned(), Instant::now());
}

/// Whether the play session's stream was ended (`end`).
pub fn ended(play_session: &str) -> bool {
    ENDED.lock().unwrap().contains_key(play_session)
}
static CAPS: LazyLock<Mutex<HashMap<String, (i64, Instant)>>> = LazyLock::new(Default::default);

/// The device's cap, in bits per second, while it holds.
pub fn cap(device: &str) -> Option<i64> {
    let device = &key(device);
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

/// A playback starts on the device at `rate` bits per second: its reports are measured from now. `source`: the file's rate
/// to go back to direct play at, bits per second: its peak over 30 s when known, else its average (the playback info
/// passes the peak, so the link must carry the peak, not only the average, before the stream plays as stored again). `direct`: the file plays as stored (no transcoding URL), so a stall of it starts
/// it again (`Verdict::restart`) rather than taking a cap in place.
pub fn started(device: &str, rate: Option<i64>, source: Option<i64>, direct: bool) {
    let device = &key(device);
    let mut watches = WATCHES.lock().unwrap();
    // A stream a cap restarted settles from its first report or segment, as a cap does: its start-up is that settle.
    let restarted = watches.get(device).is_some_and(|watch| watch.restart);
    let mut watch = Watch::new(rate, Instant::now(), if restarted { SETTLE } else { STARTUP });
    watch.awaiting = restarted;
    watch.source = source;
    watch.direct = direct;
    if direct {
        watch.in_place = false;
    }
    watches.insert(device.to_owned(), watch);
    CUTS.lock().unwrap().remove(device);
    // The picture size and the held rate belong to the previous stream: a new one takes its own from its first segment.
    SIZES.lock().unwrap().remove(device);
    HELD.lock().unwrap().remove(device);
    abr::start(device);
}

/// The rate the device's streams are capped to, bits per second: the rung the ABR holds, else the stall cap. The rung
/// starts at the stall cap and supersedes it, so it may climb above the cap once the link carries it.
pub fn limit(device: &str) -> Option<i64> {
    let device = &key(device);
    abr::limit(device).or_else(|| cap(device))
}

/// The rung the ABR holds for the device, bits per second; None before its first decision.
pub fn rung(device: &str) -> Option<i64> {
    abr::limit(&key(device))
}

/// The time a new picture size must stay what the rate permits before the stream takes it: a short swing of the rate
/// keeps the picture, only its bitrate moves.
const SIZE_HOLD: Duration = Duration::from_secs(10);

/// A device's picture size, and the size its rate permits since when.
type HeldSize = ((i64, i64), Option<((i64, i64), Instant)>);

/// Per device: the picture size its stream runs at, and the one its rate permits since when.
static SIZES: LazyLock<Mutex<HashMap<String, HeldSize>>> = LazyLock::new(Default::default);

/// The picture size for the device's next segment, from the size its rate permits now (`candidate`): the size held until
/// the candidate has stood for `SIZE_HOLD`, then the candidate. The first size, and one of half the pixels or less, is taken
/// at once.
pub fn held_size(device: &str, candidate: (i64, i64)) -> (i64, i64) {
    held_size_at(&key(device), candidate, Instant::now(), true)
}

/// `held_size` as a playlist GET reads it: the size the segment would take, nothing held (a GET starts no stream).
pub fn held_size_peek(device: &str, candidate: (i64, i64)) -> (i64, i64) {
    held_size_at(&key(device), candidate, Instant::now(), false)
}

fn held_size_at(device: &str, candidate: (i64, i64), now: Instant, settle: bool) -> (i64, i64) {
    let mut sizes = SIZES.lock().unwrap();
    let mut state = sizes.get(device).cloned().unwrap_or((candidate, None));
    let (held, pending) = (&mut state.0, &mut state.1);
    if candidate == *held {
        *pending = None;
    } else if 2 * candidate.0 * candidate.1 <= held.0 * held.1 {
        // The rate fell far: at the held size the picture would be blocks.
        *held = candidate;
        *pending = None;
    } else {
        match *pending {
            Some((c, since)) if c == candidate => {
                if now.duration_since(since) >= SIZE_HOLD {
                    *held = candidate;
                    *pending = None;
                }
            }
            _ => *pending = Some((candidate, now)),
        }
    }
    let size = state.0;
    if settle {
        sizes.insert(device.to_owned(), state);
    }
    size
}

/// The band around a held video rate in which the ABR's new cap keeps it: a step up to 50 % more keeps the ffmpeg job, as
/// a small change of `-maxrate` barely changes the picture, while a restart costs seconds of segments.
const HOLD_UP: f64 = 1.5;
/// The band's floor: a cap below this share of the held rate takes at once, the link has dropped.
const HOLD_DOWN: f64 = 0.8;
/// A higher cap inside the band is taken once it has stood this long, so the picture still reaches the final rate.
const RATE_HOLD: Duration = Duration::from_secs(60);

/// Per device: the video rate its transcode is planned at, the picture size it runs at, and since when a higher cap inside
/// the band has stood (`held_rate`).
struct Held {
    rate: i64,
    size: (i64, i64),
    above: Option<Instant>,
}

/// Per device, the `Held` of its transcode (`video_rate`).
static HELD: LazyLock<Mutex<HashMap<String, Held>>> = LazyLock::new(Default::default);

/// The video rate for the ABR's new video cap `cap` at picture `size`, at `now`: the held rate while the cap stays within the
/// band of it at the same size. A cap under the held rate is held too (a drop within the band is no drop the link needs); a
/// higher one is held until it has stood `RATE_HOLD`. Taken at once: a cap outside the band, or a size change, or nothing
/// held. Returns the rate, and since when a higher cap has stood (None when none does).
fn held_rate(held: Option<&Held>, cap: i64, size: (i64, i64), now: Instant) -> (i64, Option<Instant>) {
    let Some(held) = held else {
        return (cap, None);
    };
    let share = cap as f64 / held.rate as f64;
    if held.size != size || !(HOLD_DOWN..=HOLD_UP).contains(&share) {
        return (cap, None);
    }
    if cap <= held.rate {
        return (held.rate, None);
    }
    let since = held.above.unwrap_or(now);
    if now.duration_since(since) >= RATE_HOLD {
        (cap, None)
    } else {
        (held.rate, Some(since))
    }
}

/// The video rate the device's transcode is planned at, for the ABR's new video cap `cap` and picture `size`: the rate it
/// runs at while `held_rate` keeps it, recorded as held for the next segment.
pub fn video_rate(device: &str, cap: i64, size: (i64, i64)) -> i64 {
    video_rate_at(device, cap, size, true)
}

/// `video_rate` as a playlist GET reads it: the rate the segment would run at, nothing held.
pub fn video_rate_peek(device: &str, cap: i64, size: (i64, i64)) -> i64 {
    video_rate_at(device, cap, size, false)
}

fn video_rate_at(device: &str, cap: i64, size: (i64, i64), settle: bool) -> i64 {
    let device = key(device);
    let mut held = HELD.lock().unwrap();
    let (rate, above) = held_rate(held.get(&device), cap, size, Instant::now());
    if settle {
        held.insert(device, Held { rate, size, above });
    }
    rate
}

/// The reserve, seconds, over which a decision waits for the last one to be served.
const SETTLING_RESERVE: f64 = 20.0;

/// Segment `n` is asked from the device: the delivery before it is measured, and returned in bits per second when nothing paced it.
pub fn measure(device: &str, n: i64) -> Option<f64> {
    let device = &key(device);
    SENDING.lock().unwrap().remove(device);
    let sample = abr::asked(device, Instant::now(), n, segment_length(device, n));
    if let Some(bps) = sample {
        // The delivery before this request, measured by it: kept in the device's live window, persisted when due. The
        // task runs in the request's application context, which the cache needs.
        let owned = device.clone();
        if let Err(error) = laravel::task::background(async move {
            abr::record(&owned, bps).await;
            Ok(())
        }) {
            tracing::warn!(%error, device, "adaptive bitrate: the sample was not recorded");
        }
    }
    sample
}

/// A segment on its way to a device, until the next one is asked: what has left the server may still wait in a proxy.
#[derive(Clone, Copy)]
struct Sending {
    segment: i64,
    total: usize,
    since: Instant,
    sent: usize,
    /// Where it was at the report before, or at its start: what left since is what the link takes. The first bytes go at once
    /// into the buffers on the way.
    before: (Instant, usize),
}

static SENDING: LazyLock<Mutex<HashMap<String, Sending>>> = LazyLock::new(Default::default);

/// `sent` of the `total` bytes of segment `segment` have left for the device.
pub fn sending(device: &str, segment: i64, sent: usize, total: usize) {
    let mut all = SENDING.lock().unwrap();
    let now = Instant::now();
    let on_its_way = all.entry(key(device)).or_insert(Sending { segment, total, since: now, sent, before: (now, sent) });
    if on_its_way.segment != segment {
        *on_its_way = Sending { segment, total, since: now, sent, before: (now, sent) };
    }
    on_its_way.sent = sent;
}

/// The seconds the segment on its way still takes, at least, and the most the link carries as it shows, bits per second.
fn arrival(device: &str, now: Instant) -> Option<(f64, f64)> {
    let mut all = SENDING.lock().unwrap();
    let s = all.get_mut(device)?;
    let (at, sent) = std::mem::replace(&mut s.before, (now, s.sent));
    let whole = s.total as f64 * 8.0 / now.duration_since(s.since).as_secs_f64().max(f64::EPSILON);
    let link = (s.sent - sent.min(s.sent)) as f64 * 8.0 / now.duration_since(at).as_secs_f64().max(f64::EPSILON);
    let left = if s.sent < s.total { (s.total - s.sent) as f64 * 8.0 / link.max(1.0) } else { 0.0 };
    Some((left, whole))
}

/// Whether a stream that cannot be lightened where it plays must start again now: on the link as measured, the reserve left
/// once the next segment has come would no longer cover a restart.
fn runs_dry(rate: i64, link: f64, reserve: f64, segment: f64) -> bool {
    let lost = segment * (rate as f64 / link - 1.0);
    lost > 0.0 && reserve - lost < abr::COPY_RESTART_S
}

/// Segment `n` is asked from the device: its throughput is sampled and its rung decided under `ceiling` bits per second
/// (`abr::decide`), starting from the stall cap when none is held; the stream's measured rate follows the rung.
/// `settling`: the rate decided last is not served yet, so nothing is decided while the player's
/// reserve is safe and its segments come through.
pub fn asked(device: &str, n: i64, ceiling: i64, restart: bool, settling: bool, width: &dyn Fn(i64) -> Option<i64>) {
    let sample = measure(device, n);
    let device = &key(device);
    let now = Instant::now();
    // A segment that came slower than the rate held is news of the link: decided on at once.
    let slow = sample.zip(abr::limit(device)).is_some_and(|(bps, rate)| (bps as i64) < rate);
    if settling && !slow && abr::held(device).is_some_and(|reserve| reserve >= SETTLING_RESERVE) {
        return;
    }
    let switch = if restart { abr::COPY_RESTART_S } else { abr::RESTART_S };
    let before = abr::limit(device);
    abr::decide(device, now, ceiling, cap(device), switch);
    let after = abr::limit(device);
    if after != before && let Some(to) = after {
        tracing::info!(device, from = ?before, to, width = ?width(to), "adaptive bitrate: rung changed");
    }
    if let Some(rate) = after {
        rate_changed(device, rate);
    }
    let estimate = abr::link_carries(device);
    if let Some(watch) = WATCHES.lock().unwrap().get_mut(device)
        && !watch.back_direct
        && check_direct(watch, estimate, now, *laravel::config().section::<Transcoding>().direct_again)
    {
        watch.back_direct = true;
        tracing::info!(device, "link holds the source rate: back to direct play");
    }
}

/// Whether a transcoded stream should go back to direct play: the link's `estimate` has carried the source's rate for
/// `again` (`Transcoding::direct_again`). The source rate is the file's 30 s peak when `started` was given it, else its average. Always false for
/// a direct stream, or one whose source rate is not known. A dip below resets the time.
fn check_direct(watch: &mut Watch, estimate: Option<f64>, now: Instant, again: Duration) -> bool {
    let Some(source) = watch.source else {
        return false;
    };
    if watch.direct {
        return false;
    }
    match estimate {
        Some(link) if link >= source as f64 => {
            let since = *watch.above_since.get_or_insert(now);
            now.duration_since(since) >= again
        }
        Some(_) => {
            watch.above_since = None;
            false
        }
        // Nothing fresh is known of the link (a paced player gives few samples): the time runs on, the next sample decides.
        None => false,
    }
}

/// The device's stream is to start again as stored, when its link has carried the source's rate (`asked`): true once,
/// and the device's cap is dropped, so the restarted playback is not capped. The restart settles like a restart does.
pub fn back_to_direct(device: &str) -> bool {
    let device = &key(device);
    let mut watches = WATCHES.lock().unwrap();
    let Some(watch) = watches.get_mut(device) else {
        return false;
    };
    if !std::mem::take(&mut watch.back_direct) {
        return false;
    }
    CAPS.lock().unwrap().remove(device);
    watch.restart = true;
    true
}

/// The segments last asked per device, by index: their cut on the file's timeline (start, end), seconds. A client picks its
/// segment length (Android TV asks 10 s, stretched to whole frames) and a resume cuts irregular ones, so the ABR is given
/// these rather than `index × SEGMENT_SECONDS`.
type Cuts = std::collections::BTreeMap<i64, (f64, f64)>;
static CUTS: LazyLock<Mutex<HashMap<String, Cuts>>> = LazyLock::new(Default::default);

/// Cuts kept per device: well past a player's buffer.
const CUTS_KEPT: usize = 64;

/// Segment `index`, `start..end` (seconds on the file's timeline), is asked from the device: the reserve is measured to its
/// end, and its cut is kept for its delivery (`delivered`) and the next request's segment length (`asked`).
pub fn requested(device: &str, index: i64, start: f64, end: f64) {
    let device = &key(device);
    {
        let mut cuts = CUTS.lock().unwrap();
        let kept = cuts.entry(device.clone()).or_default();
        kept.insert(index, (start, end));
        while kept.len() > CUTS_KEPT {
            kept.pop_first();
        }
    }
    abr::requested(device, start, end);
}

/// The cut of segment `index` the device asked, if kept.
fn cut_of(device: &str, index: i64) -> Option<(f64, f64)> {
    CUTS.lock().unwrap().get(device)?.get(&index).copied()
}

/// The segment length the device plays, seconds: the last cut it asked (the one before `index`), else the default.
fn segment_length(device: &str, index: i64) -> f64 {
    CUTS.lock()
        .unwrap()
        .get(device)
        .and_then(|kept| kept.range(..index).next_back().or_else(|| kept.last_key_value()).map(|(_, c)| *c))
        .map(|(start, end)| end - start)
        .filter(|length| *length > 0.0)
        .unwrap_or(super::SEGMENT_SECONDS as f64)
}

/// The link's rate the device may play a file as stored at, bits per second: its measured link (the last sample, else the
/// persisted average), at least `FLOOR`; None when it was never measured, so there is no limit: the file starts as stored,
/// and a stall of it restarts it transcoded at its cap.
pub async fn direct_max(device: &str) -> Option<i64> {
    prepare(device).await;
    abr::estimate(&key(device)).map(|link| (link as i64).max(FLOOR))
}

/// The device's link is read before its first segment is decided, once per stream.
pub async fn prepare(device: &str) {
    abr::prepare(&key(device)).await;
}

/// A segment of `bytes` was delivered to the device, its first body byte polled at `body_at`. The ABR measures it at the
/// device's next request (`asked`), so a body dropped before its end is not reported.
pub fn delivered(device: &str, index: i64, body_at: Instant, bytes: usize) {
    let device = key(device);
    let cut = cut_of(&device, index);
    if let (Some((start, end)), Some(watch)) = (cut.filter(|(start, end)| end > start), WATCHES.lock().unwrap().get_mut(&device)) {
        // Told as it leaves: it is the one on its way.
        (watch.weight, watch.segment) = (Some((bytes as f64 * 8.0 / (end - start)) as i64), end - start);
    }
    let end = cut.map_or_else(|| abr::segment_end(&device, index), |(_, end)| end);
    abr::delivered_to(&device, index, end, body_at, bytes);
}

/// The device's stream changed rate in place (a transcode taking its cap): the reports before measured the old one.
pub fn rate_changed(device: &str, rate: i64) {
    let device = &key(device);
    if let Some(watch) = WATCHES.lock().unwrap().get_mut(device)
        && watch.rate != Some(rate)
    {
        watch.rate = Some(rate);
        watch.reports.clear();
    }
}

/// The device is served a stream at `rate` bits per second, as its segments say: a playback whose PlaybackInfo came
/// before a restart, or from a client that skips it, is measured too. A rate off by more than a tenth is a new stream.
/// `in_place`: the stream can take a cap on its next segment (`hls::plan`).
pub fn serving(device: &str, rate: i64, in_place: bool) {
    let device = &key(device);
    let segment = segment_length(device, i64::MAX);
    let mut watches = WATCHES.lock().unwrap();
    let watch = watches.entry(device.to_owned()).or_insert_with(|| Watch::new(None, Instant::now(), STARTUP));
    watch.heard(Instant::now());
    (watch.in_place, watch.segment) = (in_place, segment);
    match watch.rate {
        None => watch.rate = Some(rate),
        Some(known) if (known - rate).abs() * 10 > known => {
            watch.rate = Some(rate);
            watch.reports.clear();
        }
        Some(_) => {}
    }
}

/// The seconds the device's player holds past its position; None before its first report.
pub fn reserve(device: &str) -> Option<f64> {
    abr::held(&key(device))
}

/// The reserve, seconds, kept when a segment heavier than the rate decided is served.
const PAYABLE_KEEP: f64 = 10.0;

/// The bits the device's reserve pays for on its link as measured now, `PAYABLE_KEEP` seconds kept; None when the link has no
/// fresh measure.
pub fn payable(device: &str) -> Option<f64> {
    let device = &key(device);
    let link = abr::link_carries(device)?;
    Some((abr::held(device)? - PAYABLE_KEEP).max(0.0) * link)
}

/// The seconds the device's player fills to, once this stream has shown it.
pub fn fills_to(device: &str) -> Option<f64> {
    larafin_abr::fills_to(&key(device))
}

/// The device stopped playing.
pub fn stopped(device: &str) {
    let device = &key(device);
    HELD.lock().unwrap().remove(device);
    SIZES.lock().unwrap().remove(device);
    CUTS.lock().unwrap().remove(device);
    SENDING.lock().unwrap().remove(device);
    let mut watches = WATCHES.lock().unwrap();
    // A player restarting a stream a cap ended may stop the old one before it asks PlaybackInfo again: the restart is
    // kept for the playback that follows.
    match watches.get(device) {
        Some(watch) if watch.restart => {
            let mut carry = Watch::new(None, Instant::now(), SETTLE);
            carry.restart = true;
            carry.awaiting = true;
            watches.insert(device.to_owned(), carry);
        }
        _ => {
            watches.remove(device);
        }
    }
    abr::stop(device);
}

/// A cap just set on a device.
#[derive(Debug, PartialEq)]
pub struct Verdict {
    pub cap: i64,
    /// The stream cannot take the cap where it plays (a copy the server cannot encode in its codec in real time, an fMP4
    /// stream whose header fixes codec and size): the player is to start it again at its position, at the capped rate.
    pub restart: bool,
}

/// A progress report of the device; the cap it set, when its playback stalls. `encoding_behind`: a transcode below real
/// time, which `speed` lightens on its own; the link is not to blame then.
pub fn report(device: &str, position_ticks: Option<i64>, paused: bool, encoding_behind: bool) -> Option<Verdict> {
    report_at(device, Instant::now(), position_ticks, paused, encoding_behind)
}

/// `report` as of `now`.
fn report_at(device: &str, now: Instant, position_ticks: Option<i64>, paused: bool, encoding_behind: bool) -> Option<Verdict> {
    let device = &key(device);
    let position = position_ticks? as f64 / 1e7;
    abr::report(device, now, position, paused);
    let mut watches = WATCHES.lock().unwrap();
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
        let reserve = abr::held(device)?;
        if let Some((left, link)) = arrival(device, now) {
            // The reserve counts the segment asked, which is not there yet: the next one would be asked.
            let there = reserve - watch.segment;
            if link < weight as f64 {
                return (there - left - until_next < abr::COPY_RESTART_S).then_some((link, there));
            }
        }
        let link = abr::link_carries(device)?;
        runs_dry(weight, link, reserve, watch.segment).then_some((link, reserve))
    };
    if !watch.in_place
        && !paused
        && let Some((link, reserve)) = dry()
    {
        let cap = ((link / MARGIN) as i64).max(FLOOR);
        CAPS.lock().unwrap().insert(device.to_owned(), (cap, now));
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
    let mut caps = CAPS.lock().unwrap();
    let held = caps.get(device).filter(|(_, at)| at.elapsed() < HOLD).map(|&(bps, _)| bps);
    let cap = held.map_or(cap, |held| held.min(cap));
    caps.insert(device.to_owned(), (cap, now));
    // The reports measured the old rate: the next verdict waits for reports at the new one.
    watch.reports.clear();
    watch.started = now;
    watch.quiet = SETTLE;
    let restart = !watch.in_place;
    watch.restart = restart;
    abr::stalled(device, cap);
    tracing::warn!(device, rate, share, cap, restart, "playback stalls: stream capped to the link");
    Some(Verdict { cap, restart })
}

/// The share of real time the playback moved over the reports, (seconds ago, media seconds, paused) oldest first: the
/// last run without a seek, if it spans the window. A pause ends the run, unless it is a buffering stall (`BUFFERING_MAX`):
/// short paused stretches, each followed by a playing report, count as the run's wall time, but only when the run holds
/// two of them; a single one is the user's pause and ends the run as before. Returns the share and the number of short
/// stretches counted (the rebuffers).
fn share_played(reports: &[(f64, f64, bool)]) -> Option<(f64, usize)> {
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

/// What came through (`rate` times the share played; an assumed share when nothing moved), less the margin.
fn cap_for(rate: i64, share: f64) -> i64 {
    let came = rate as f64 * share.max(UNKNOWN_SHARE);
    ((came / MARGIN) as i64).max(FLOOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGAIN: Duration = Duration::from_secs(180);

    /// Reports every `step` seconds over `span` seconds, the position moving `speed` seconds per second.
    fn reports(span: f64, step: f64, speed: f64) -> Vec<(f64, f64, bool)> {
        let n = (span / step) as usize;
        (0..=n).map(|i| (span - i as f64 * step, 100.0 + i as f64 * step * speed, false)).collect()
    }

    #[test]
    fn a_stream_starts_again_while_it_still_has_something_to_play() {
        // 6 s segments of 8 Mbit/s on a link of 2: each takes 24 s, and 18 s of the reserve.
        assert!(!runs_dry(8_000_000, 2e6, 50.0, 6.0) && !runs_dry(8_000_000, 2e6, 24.0, 6.0));
        assert!(runs_dry(8_000_000, 2e6, 23.9, 6.0));
        assert!(!runs_dry(8_000_000, 8e6, 1.0, 6.0), "a link that carries it is left alone, whatever the reserve");
    }

    #[test]
    fn a_picture_size_changes_only_after_it_stood_ten_seconds() {
        let d = "test-device-size-hold";
        let t0 = Instant::now();
        assert_eq!(held_size_at(d, (1280, 720), t0, true), (1280, 720), "the first size at once");
        assert_eq!(held_size_at(d, (1920, 1080), t0 + Duration::from_secs(3), true), (1280, 720), "a new size waits");
        assert_eq!(held_size_at(d, (1280, 720), t0 + Duration::from_secs(6), true), (1280, 720), "a swing back resets it");
        assert_eq!(held_size_at(d, (1920, 1080), t0 + Duration::from_secs(9), true), (1280, 720));
        assert_eq!(held_size_at(d, (1920, 1080), t0 + Duration::from_secs(18), true), (1280, 720), "9 s is not 10");
        assert_eq!(held_size_at(d, (1920, 1080), t0 + Duration::from_secs(19), true), (1920, 1080), "10 s: taken");
        SIZES.lock().unwrap().remove(d);
    }

    #[test]
    fn a_video_rate_is_held_within_the_band_at_the_same_size() {
        let size = (1280, 720);
        let t0 = Instant::now();
        let held = Held { rate: 3_000_000, size, above: None };
        assert_eq!(held_rate(Some(&held), 3_200_000, size, t0), (3_000_000, Some(t0)), "within the band: held, its wait starts now");
        assert_eq!(held_rate(Some(&held), 2_500_000, size, t0), (3_000_000, None), "a lower cap in the band: held");
        assert_eq!(held_rate(Some(&held), 2_300_000, size, t0), (2_300_000, None), "below 0.8 times: taken at once");
        assert_eq!(held_rate(Some(&held), 4_600_000, size, t0), (4_600_000, None), "above 1.5 times: taken at once");
        assert_eq!(held_rate(Some(&held), 3_200_000, (1920, 1080), t0), (3_200_000, None), "a size change: taken");
        assert_eq!(held_rate(None, 3_200_000, size, t0), (3_200_000, None), "nothing held: taken");
    }

    #[test]
    fn a_higher_cap_in_the_band_is_taken_once_it_stood_a_minute() {
        let size = (1280, 720);
        let t0 = Instant::now();
        let held = Held { rate: 3_000_000, size, above: None };
        // 4.2 Mbit/s is in the band (1.4 times): held at first, its wait starts now.
        let (rate, above) = held_rate(Some(&held), 4_200_000, size, t0);
        assert_eq!((rate, above), (3_000_000, Some(t0)), "held while it is new");
        let waiting = Held { rate, size, above };
        let at = |secs| t0 + Duration::from_secs(secs);
        assert_eq!(held_rate(Some(&waiting), 4_200_000, size, at(59)), (3_000_000, Some(t0)), "59 s: still held");
        assert_eq!(held_rate(Some(&waiting), 4_200_000, size, at(60)), (4_200_000, None), "60 s: taken");
        // A drop within the band in between resets the wait: the higher cap starts it again.
        let (rate, above) = held_rate(Some(&waiting), 3_000_000, size, at(30));
        assert_eq!((rate, above), (3_000_000, None), "a cap back at the held rate resets the wait");
        let reset = Held { rate, size, above };
        assert_eq!(held_rate(Some(&reset), 4_200_000, size, at(70)), (3_000_000, Some(at(70))), "the wait starts again at 70 s");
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
        started(device, Some(16_000_000), None, false);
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
        let cap = report(device, Some((115.0 * 1e7) as i64), false, false).unwrap().cap;
        // The report comes a few microseconds after the backdated ones: the share is a hair under one half.
        assert!((cap - cap_for(16_000_000, 0.5)).abs() < 1_000);
        assert_eq!(capped(device, Some(120_000_000)), Some(cap));
        assert_eq!(capped(device, Some(1_000_000)), Some(1_000_000));
        // A transcode below real time is not the link's fault.
        started(device, Some(16_000_000), None, false);
        assert_eq!(report(device, Some(0), false, true), None);
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    /// A watch backdated past its quiet time, fed a run at half real time.
    fn stall(device: &str) {
        let mut watches = WATCHES.lock().unwrap();
        let watch = watches.get_mut(device).unwrap();
        let now = Instant::now();
        watch.started = now - Duration::from_secs(120);
        for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
            watch.reports.push_back((now - Duration::from_secs(ago), 100.0 + i as f64 * 5.0, false));
        }
    }

    #[test]
    fn a_playback_without_playback_info_is_measured_from_its_segments() {
        let device = "test-device-restart";
        // Reports before any segment: the server restarted mid-playback, the rate is unknown.
        assert_eq!(report(device, Some(0), false, false), None);
        serving(device, 16_000_000, false);
        stall(device);
        // A stream that cannot take the cap in place asks the player to start again.
        assert_eq!(report(device, Some((115.0 * 1e7) as i64), false, false).map(|v| v.restart), Some(true));
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    #[test]
    fn serving_keeps_the_reports_of_the_same_stream() {
        let device = "test-device-serving";
        started(device, Some(16_000_000), None, false);
        report(device, Some(0), false, false);
        serving(device, 15_500_000, true);
        assert_eq!(WATCHES.lock().unwrap()[device].reports.len(), 1);
        serving(device, 8_000_000, true);
        let watches = WATCHES.lock().unwrap();
        assert_eq!((watches[device].rate, watches[device].reports.len()), (Some(8_000_000), 0));
        drop(watches);
        stopped(device);
    }

    #[test]
    fn a_cap_settles_before_the_next_verdict() {
        let device = "test-device-settle";
        started(device, Some(16_000_000), None, false);
        stall(device);
        let first = report(device, Some((115.0 * 1e7) as i64), false, false).unwrap().cap;
        // The segments buffered at the old rate still stall the player: no second, lower cap yet.
        {
            let mut watches = WATCHES.lock().unwrap();
            let watch = watches.get_mut(device).unwrap();
            let now = Instant::now();
            watch.started = now - Duration::from_secs(40);
            for (i, ago) in [30u64, 20, 10].into_iter().enumerate() {
                watch.reports.push_back((now - Duration::from_secs(ago), 200.0 + i as f64 * 2.0, false));
            }
        }
        assert_eq!(report(device, Some((205.0 * 1e7) as i64), false, false), None);
        assert_eq!(cap(device), Some(first));
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    #[test]
    fn an_alias_reaches_the_signed_in_device_cap() {
        CAPS.lock().unwrap().insert("test-signed-in".to_owned(), (5_000_000, Instant::now()));
        alias("test-per-user-id", "test-signed-in");
        assert_eq!(capped("test-per-user-id", Some(100_000_000)), Some(5_000_000));
        CAPS.lock().unwrap().remove("test-signed-in");
    }

    #[test]
    fn an_ended_play_session_stays_ended() {
        assert!(!ended("test-session"));
        end("test-session");
        assert!(ended("test-session"));
    }

    /// A stream capped with a restart: the player starts it again at the capped rate, as a new playback.
    fn restarted_by_a_cap(device: &str) {
        started(device, Some(16_000_000), None, false);
        serving(device, 16_000_000, false);
        stall(device);
        let verdict = report(device, Some((115.0 * 1e7) as i64), false, false).unwrap();
        assert!(verdict.restart);
        CAPS.lock().unwrap().remove(device);
    }

    /// The restarted playback's first report, then a run of reports at share 0.76 of real time over its last 30 s. Its
    /// `started` is backdated by `started_ago` seconds when given (else its first report sets it).
    fn restarted_run(device: &str, started_ago: Option<u64>) -> Option<Verdict> {
        assert_eq!(report(device, Some(0), false, false), None);
        let mut watches = WATCHES.lock().unwrap();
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
        report(device, Some((122.8 * 1e7) as i64), false, false)
    }

    #[test]
    fn a_restarted_playback_settles_for_60_seconds_from_its_first_report() {
        let device = "test-device-restart-settle";
        restarted_by_a_cap(device);
        // The player's new PlaybackInfo, at the capped rate: its first report, then 0.76 of real time, all within the settle.
        started(device, Some(4_046_229), None, false);
        assert_eq!(restarted_run(device, None), None);
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    #[test]
    fn a_restarted_playback_with_a_real_stall_gets_a_verdict_after_the_settle() {
        let device = "test-device-restart-stall";
        restarted_by_a_cap(device);
        started(device, Some(4_046_229), None, false);
        // The settle is counted from the first report: 61 s later, the same 0.76 run is past it and a verdict is due.
        assert_eq!(restarted_run(device, Some(61)).map(|v| v.cap < 4_046_229), Some(true));
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    #[test]
    fn a_restart_survives_the_player_stopping_the_old_stream() {
        let device = "test-device-restart-stop";
        restarted_by_a_cap(device);
        stopped(device);
        started(device, Some(4_046_229), None, false);
        assert_eq!(restarted_run(device, None), None);
        CAPS.lock().unwrap().remove(device);
        stopped(device);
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

    /// A direct watch at 3.5 Mbit/s fed the reports `points` (seconds from its start, media seconds, paused): the first
    /// verdict's (seconds, restart).
    fn first_verdict(device: &str, points: &[(u64, f64, bool)]) -> Option<(u64, bool)> {
        let t0 = Instant::now();
        started(device, Some(3_500_000), None, true);
        WATCHES.lock().unwrap().get_mut(device).unwrap().started = t0;
        let found = points.iter().find_map(|&(secs, pos, paused)| {
            let at = t0 + Duration::from_secs(secs);
            report_at(device, at, Some((pos * 1e7) as i64), paused, false).map(|v| (secs, v.restart))
        });
        CAPS.lock().unwrap().remove(device);
        stopped(device);
        found
    }

    #[test]
    fn two_rebuffers_are_a_stall_whatever_the_share() {
        // Playing 0-10 s, paused 10-13 s, playing 13-27 s, paused 27-32 s, playing 32-42 s: 34 s played of 42, share 0.81.
        let points = [(0, 0.0, false), (10, 10.0, true), (13, 10.0, false), (23, 20.0, false), (27, 24.0, true), (32, 24.0, false), (42, 34.0, false)];
        let (at, restart) = first_verdict("test-device-two-rebuffers", &points).expect("a verdict");
        assert!(at <= 42 && restart, "verdict at {at} s, restart {restart}");
        // The same playing without the report at 32 s: its only verdict is the one at 42 s, on a share above STALLING, so
        // only the rebuffers make it a stall.
        let without_32 = [(0, 0.0, false), (10, 10.0, true), (13, 10.0, false), (23, 20.0, false), (27, 24.0, true), (42, 34.0, false)];
        assert_eq!(first_verdict("test-device-two-rebuffers-42", &without_32), Some((42, true)));
    }

    #[test]
    fn a_direct_stream_that_stalls_restarts() {
        let device = "test-device-direct-stall";
        started(device, Some(16_000_000), Some(16_000_000), true);
        stall(device);
        assert_eq!(report(device, Some((115.0 * 1e7) as i64), false, false).map(|v| v.restart), Some(true));
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    /// A transcoded watch of a source at `source` bits per second.
    fn transcoded(source: i64, now: Instant) -> Watch {
        let mut watch = Watch::new(Some(source), now, SETTLE);
        watch.source = Some(source);
        watch
    }

    #[test]
    fn a_link_below_the_source_rate_resets_the_direct_timer() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0, AGAIN));
        assert!(watch.above_since.is_some());
        assert!(!check_direct(&mut watch, Some(7_999_999.0), t0 + Duration::from_secs(10), AGAIN));
        assert_eq!(watch.above_since, None);
        assert!(!check_direct(&mut watch, None, t0, AGAIN));
        assert_eq!(watch.above_since, None);
    }

    #[test]
    fn the_link_must_carry_the_source_rate_for_three_minutes() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        let above = Some(9_000_000.0);
        assert!(!check_direct(&mut watch, above, t0, AGAIN));
        assert!(!check_direct(&mut watch, above, t0 + Duration::from_secs(179), AGAIN));
        assert!(check_direct(&mut watch, above, t0 + Duration::from_secs(180), AGAIN));
    }

    #[test]
    fn a_dip_restarts_the_three_minutes() {
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let mut watch = transcoded(8_000_000, t0);
        let above = Some(9_000_000.0);
        assert!(!check_direct(&mut watch, above, at(0), AGAIN));
        assert!(!check_direct(&mut watch, Some(1_000_000.0), at(100), AGAIN));
        assert!(!check_direct(&mut watch, above, at(120), AGAIN));
        assert!(!check_direct(&mut watch, above, at(299), AGAIN), "179 s since the link came back");
        assert!(check_direct(&mut watch, above, at(300), AGAIN));
    }

    #[test]
    fn a_direct_stream_never_goes_back() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        watch.direct = true;
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0, AGAIN));
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0 + Duration::from_secs(600), AGAIN));
    }

    #[test]
    fn a_start_up_is_not_a_stall() {
        let device = "test-device-start-up";
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        started(device, Some(16_000_000), None, false);
        WATCHES.lock().unwrap().get_mut(device).unwrap().started = t0;
        // Position 0 for the first 10 s (the first frame loading, IsPaused false), then playing at speed 1 for 30 s.
        let mut verdicts = 0;
        for secs in (0..=40u64).step_by(2) {
            let pos = (secs as f64 - 10.0).max(0.0);
            if report_at(device, at(secs), Some((pos * 1e7) as i64), false, false).is_some() {
                verdicts += 1;
            }
        }
        assert_eq!(verdicts, 0, "a start-up that then plays is no stall");
        stopped(device);
    }

    #[test]
    fn a_start_that_never_moves_is_a_stall() {
        let device = "test-device-start-stuck";
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        started(device, Some(16_000_000), None, false);
        WATCHES.lock().unwrap().get_mut(device).unwrap().started = t0;
        // Position 0 every 2 s for 40 s: the first verdict comes once START_MAX (30 s) has passed.
        let stalled_at = (0..=40u64)
            .step_by(2)
            .find(|&secs| report_at(device, at(secs), Some(0), false, false).is_some());
        assert_eq!(stalled_at, Some(START_MAX.as_secs()), "the first verdict at START_MAX");
        CAPS.lock().unwrap().remove(device);
        stopped(device);
    }

    /// Android TV asks 10 s segments, stretched to 10.4167 s, and a resume at 89.458 s cuts irregular ones first: the ABR
    /// is given those cuts, not `index × SEGMENT_SECONDS` (which put segment 49's end at 150 s, behind a position of 382 s,
    /// and held the reserve at 0).
    #[test]
    fn a_resumed_stream_of_ten_second_segments_is_measured_on_its_own_cuts() {
        let device = "test-device-cuts-resume";
        let d = &key(device);
        let irregular = [89.79, 95.706, 101.79, 103.081, 104.165, 113.873, 122.29];
        let end_of = |n: i64| if n < 19 { irregular[(n - 12) as usize] } else { 132.706 + 10.4167 * (n - 19) as f64 };
        let mut start = 89.458;
        for n in 12..=49 {
            requested(device, n, start, end_of(n));
            start = end_of(n);
        }
        assert_eq!(cut_of(d, 49).map(|(_, end)| end), Some(end_of(49)), "segment 49 ends where it was cut");
        assert!((end_of(49) - 382.0) > 60.0, "a position of 382 s leaves about a minute served ahead");
        let length = segment_length(d, 50);
        assert!((length - 10.4167).abs() < 1e-6, "the next request's segment is the last cut's length, got {length}");
        assert!((segment_length(d, 16) - (103.081 - 101.79)).abs() < 1e-6, "an earlier index takes the cut before it");
        assert_eq!(segment_length("test-device-no-cuts", 3), crate::hls::SEGMENT_SECONDS as f64, "without a cut, the default");
        CUTS.lock().unwrap().remove(d);
    }
}
