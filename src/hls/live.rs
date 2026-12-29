//! The encoder without restarts (`crates/streaming/encoder`): one process per playback, whose rate, picture size and audio change at a
//! segment boundary on a command, where `job` restarts ffmpeg. It takes every copied video, in MPEG-TS or fMP4, and the H.264
//! streams it can make, in software or on a card (`Setting::of`); a copied H.264 one in MPEG-TS turns into an encoding, and back,
//! in the same process; anything else, and any failure, goes to `job`. Off when the program is not configured.
//!
//! A higher rate is a command: the segments already made are served as they are, and the ABR waits for the new rate to be
//! served before it decides again (`settling`). A lower rate is a command too: the few segments already made at the higher one
//! are served while the player's reserve pays for them; only when it does not does the run start again.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use laravel::str::Uuid;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};

use super::Plan;
use crate::models::MediaStream;
use super::job::Owner;

/// A run nobody asks a segment of ends after this, as `job`'s.
const IDLE: Duration = Duration::from_secs(60);
/// The longest wait for a segment, then for a command's answer, before ffmpeg takes over.
const WAIT: Duration = Duration::from_secs(20);
const ANSWER: Duration = Duration::from_secs(3);
/// A run pauses this far ahead of the segment asked, seconds: short, since a command only reaches what is not made yet.
const AHEAD: f64 = 6.0;
/// Where a copied film's timestamps start in MPEG-TS, seconds: the muxer's own delay (`master` tells it to the subtitles).
const COPY_CLOCK: f64 = 1.4;
/// And any film's in fMP4: more than a decode time lies before the first picture, as Safari drops a video that starts below 0.
const MP4_CLOCK: f64 = 1.0;
const TOO_SLOW: &str = "slower than real time";

/// What a command may change: the picture's box, the video's rate, and the audio, copied (None) or encoded at a rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// The video as it is in the file; its size and rate are then the file's.
    copy: bool,
    size: (i64, i64),
    rate: i64,
    audio: Option<Option<i64>>,
    /// The whole stream's rate, a copied track's included.
    total: i64,
    /// The picture's chain, with the text subtitle it draws (`Spec::filter`).
    filter: String,
}

/// The stream of a picture subtitle, which the encoder reads beside the video.
fn pictures(track: &MediaStream) -> Option<i64> {
    let drawn = matches!(track.codec.as_deref(), Some("PGSSUB" | "DVDSUB" | "DVBSUB" | "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle"));
    track.index.filter(|_| drawn && !track.is_external)
}

impl Setting {
    /// The setting of `plan` with what never changes in its stream; None when the encoder does not make such a stream.
    /// `source`: the file's video, and the rate of its copy in all.
    pub fn of(plan: &Plan, source: Option<&MediaStream>, whole: Option<i64>) -> Option<(Self, String)> {
        let copy = plan.copy_video;
        let fixed = plan.hevc || plan.exact || !plan.video.live() || plan.burn.as_ref().is_some_and(|(track, _)| !super::text(track) && pictures(track).is_none());
        if (fixed && !copy) || plan.fps.is_none_or(|fps| fps <= 0.0) {
            return None;
        }
        let audio = match &plan.audio {
            None => None,
            Some(track) => {
                let codec = track.codec.as_deref()?;
                if plan.sample_rate.is_some_and(|r| Some(r) != track.sample_rate) {
                    return None;
                }
                let same = plan.channels.is_none_or(|c| Some(c) == track.channels);
                match (codec, plan.audio_codec) {
                    ("ac3" | "eac3" | "aac", None) if !super::translate::is_he_aac(Some(track)) => Some(None),
                    ("ac3" | "eac3" | "aac", Some(to)) if to == codec && same && !super::translate::is_he_aac(Some(track)) => Some(Some(plan.audio_bitrate?)),
                    // Of a codec this server does not make: as it is, all along.
                    (_, None) if copy => Some(None),
                    // Decoded, then encoded all along: with fewer channels when the player takes fewer.
                    (from, Some(to @ ("ac3" | "eac3" | "aac"))) if from != to => Some(Some(plan.audio_bitrate?)),
                    _ => return None,
                }
            }
        };
        let heard = audio.map_or(0, |encoded| encoded.unwrap_or_else(|| super::translate::full_audio_rate(plan)));
        let (size, rate) = if copy {
            let v = source?;
            ((v.width?, v.height?), whole.map(|whole| whole - heard).or(v.bit_rate).filter(|rate| *rate > 0).unwrap_or(i64::MAX / 4))
        } else {
            ((plan.width?, plan.height?), plan.video_bitrate?)
        };
        let setting = Setting { copy, size, rate, audio, total: rate + heard, filter: String::new() };
        // What an encoder of another codec makes is fixed for the run; a copied track's own codec is its own.
        let made = plan.audio.as_ref().filter(|a| plan.audio_codec.is_some_and(|to| a.codec.as_deref() != Some(to))).map(|_| (plan.audio_codec, plan.channels));
        // A text subtitle joins a run that goes on (`filter`); a picture one is read by the encoder from its start.
        let burnt = plan.burn.as_ref().and_then(|(track, _)| pictures(track));
        // A track that is only ever copied, or an fMP4 stream, whose header is written once, cannot join what the other way makes.
        let kept = plan.audio.as_ref().is_some_and(|a| plan.audio_codec.is_none() && !matches!(a.codec.as_deref(), Some("ac3" | "eac3" | "aac")));
        let alone = (kept, plan.fmp4.then_some((copy, audio)), plan.m2ts);
        let stable = format!("{:?}|{}|{:?}|{made:?}|{:?}|{burnt:?}|{}|{alone:?}", plan.video, plan.segment_ms, plan.audio.as_ref().and_then(|a| a.index), plan.fps, plan.keyed);
        Some((setting, stable))
    }

    fn video(&self) -> Value {
        json!({ "maxrate": self.rate, "bufsize": self.rate * 2, "width": self.size.0, "height": self.size.1 })
    }

    /// The command that turns `from` into this setting at segment `n`, and the number of its answers.
    fn command(&self, from: &Setting, n: i64) -> (String, usize) {
        let mut command = json!({ "from": n });
        if self.copy {
            if !from.copy {
                command["video"] = json!({ "copy": true });
            }
        } else {
            command["video"] = self.video();
            // The size opens a new encoder: named only when it changes.
            if self.filter != from.filter {
                command["video"]["filter"] = json!(self.filter);
            } else if self.size == from.size && !from.copy {
                command["video"] = json!({ "maxrate": self.rate, "bufsize": self.rate * 2 });
            }
            if from.copy {
                command["video"]["copy"] = json!(false);
            }
        }
        if let (Some(audio), false) = (&self.audio, self.audio == from.audio) {
            command["audio"] = audio.map_or(json!({ "copy": true }), |rate| json!({ "bitrate": rate }));
        }
        let answers = ["video", "audio"].iter().filter(|kind| !command[**kind].is_null()).count();
        (command.to_string(), answers)
    }
}

/// A stream for the encoder: what `job` gets as ffmpeg's arguments.
pub struct Spec {
    pub program: String,
    pub libraries: PathBuf,
    pub item: Uuid,
    pub file: PathBuf,
    pub setting: Setting,
    pub stable: String,
    /// Where the segments of this setting are cached.
    pub dir: String,
    /// The film's time segment `n` starts at.
    pub start: f64,
    /// The sizes the stream can take, as its master playlist names them.
    pub steps: Vec<(i64, i64)>,
    /// A copy's playlist is taken over: where its segments start, from `n` on.
    pub cuts: Option<Vec<f64>>,
    pub length: f64,
    pub burst: f64,
    pub read_rate: f64,
    /// The bits the player's reserve pays for on the link as measured; None when either is not known.
    pub payable: Option<f64>,
    pub plan: Plan,
}

impl Spec {
    /// The picture's chain, its text subtitle drawn last, on the scaled picture.
    fn filter(&self) -> String {
        let scaled = self.plan.video.live_chain("{w}", "{h}");
        // The caller made sure that the subtitle's filter can be written.
        match self.plan.burn.as_ref().filter(|(track, _)| super::text(track)).and_then(|(track, rank)| super::args::drawn(&self.file, track, *rank).ok()) {
            Some(drawn) => format!("{scaled},{drawn}"),
            None => scaled,
        }
    }

    /// An item made too slowly goes down to the stream's next step. False when it has none: decoding is what is slow, and
    /// ffmpeg's streams are lightened further (`speed`).
    fn fit(&mut self) -> bool {
        if self.setting.copy {
            return false;
        }
        let Some(slow) = SLOWED.lock().unwrap().get(&self.item).copied().filter(|slow| *slow <= self.setting.size.0) else { return false };
        let Some(&size) = self.steps.iter().filter(|step| step.0 < slow).max_by_key(|step| step.0) else { return false };
        self.setting.size = size;
        true
    }

    fn job(&self, n: i64, out: &Path) -> Value {
        let mut video = json!({ "maxrate": self.setting.rate, "bufsize": self.setting.rate * 2 });
        if self.plan.video.hardware() {
            video["encoder"] = json!(self.plan.video.encoder);
            video["options"] = json!(self.plan.video.settings(self.setting.rate));
        } else {
            let (preset, crf) = self.plan.video.quality();
            (video["preset"], video["crf"], video["x264opts"]) = (json!(preset), json!(crf), json!(super::hardware::X264_HLS));
        }
        let audio = self.plan.audio.as_ref().map(|track| match self.setting.audio.flatten() {
            None => json!({ "stream": track.index, "copy": true }),
            Some(rate) => json!({ "stream": track.index, "codec": self.plan.audio_codec, "bitrate": rate, "channels": self.plan.channels.or(track.channels) }),
        });
        let mut job = json!({
            "input": self.file, "start": self.start, "segment_length": self.length, "first_segment": n, "output_dir": out,
            "filter": self.setting.filter, "width": self.setting.size.0, "height": self.setting.size.1,
            "video": video,
            "read_rate": self.read_rate, "read_burst": self.burst,
        });
        if let Some(audio) = audio {
            job["audio"] = audio;
        }
        if let Some(card) = self.plan.video.card() {
            job["hardware"] = card;
        }
        if let Some(cuts) = &self.cuts {
            job["cuts"] = json!(cuts);
            job["base"] = json!(COPY_CLOCK);
        }
        if self.plan.fmp4 {
            job["container"] = json!("mp4");
            job["base"] = json!(MP4_CLOCK);
        }
        job["copy"] = json!(self.setting.copy);
        job["m2ts"] = json!(self.plan.m2ts);
        if let Some(stream) = self.plan.burn.as_ref().and_then(|(track, _)| pictures(track)) {
            job["pictures"] = json!(stream);
        }
        job
    }
}

/// A command sent and not answered yet.
struct Sent {
    dir: String,
    setting: Setting,
    answers: usize,
    from: i64,
}

#[derive(Default)]
struct State {
    /// The settings in effect, each from its segment on, with the cache folder of its segments.
    timeline: Vec<(i64, String, Setting)>,
    sent: VecDeque<Sent>,
    /// Set once the process ended or refused a command: why.
    ended: Option<String>,
}

struct Run {
    stable: String,
    owner: Owner,
    item: Uuid,
    start: i64,
    length: f64,
    dir: PathBuf,
    ext: &'static str,
    pid: Option<Pid>,
    stdin: tokio::sync::Mutex<ChildStdin>,
    state: Mutex<State>,
    written: AtomicI64,
    asked: AtomicI64,
    touched: Mutex<Instant>,
    paused: AtomicBool,
    speed: Mutex<Option<Speed>>,
}

/// The film's time the encoder reached, `at` when last `seen`, and where it was as the measure began: its speed, from its first
/// pictures on, the opening of the film left out.
struct Speed {
    since: Instant,
    from: f64,
    seen: Instant,
    at: f64,
}

static RUNS: LazyLock<Mutex<HashMap<String, Arc<Run>>>> = LazyLock::new(Default::default);
static DECIDING: LazyLock<larafin_turns::Turns> = LazyLock::new(Default::default);
/// The width an item was made too slowly at, until its playback ends: it is made at a smaller step.
static SLOWED: LazyLock<Mutex<HashMap<Uuid, i64>>> = LazyLock::new(Default::default);
/// The items the encoder refused, failed on or made too slowly, until the server restarts: ffmpeg makes them.
static REFUSED: LazyLock<Mutex<HashSet<Uuid>>> = LazyLock::new(Default::default);

impl Run {
    /// The last whole segment: the encoder names one once it is whole.
    fn written(&self) -> i64 {
        let mut n = self.written.load(Relaxed);
        while self.file(n + 1).exists() {
            n += 1;
        }
        self.written.store(n, Relaxed);
        n
    }

    fn file(&self, n: i64) -> PathBuf {
        self.dir.join(format!("{n}.{}", self.ext))
    }

    fn signal(&self, signal: Signal) {
        if let Some(pid) = self.pid.filter(|_| self.state.lock().unwrap().ended.is_none()) {
            let _ = kill_process(pid, signal);
        }
    }

    fn pause(&self, paused: bool) {
        if self.paused.swap(paused, Relaxed) != paused {
            self.signal(if paused { Signal::STOP } else { Signal::CONT });
        }
    }

    /// Runs while less than `AHEAD` is made past segment `n`, or a command waits for its answer; paused otherwise. Woken at
    /// each request, a light picture gained more film than the player played: minutes of an old rate stood before the next.
    fn pace(&self, n: i64) {
        let ahead = (self.written() - n) as f64 * self.length;
        let answering = !self.state.lock().unwrap().sent.is_empty();
        self.pause(!answering && ahead >= AHEAD.max(2.0 * self.length));
    }

    fn end(&self, why: &str) {
        self.signal(Signal::KILL);
        self.state.lock().unwrap().ended.get_or_insert(why.to_owned());
    }

    /// The setting segment `n` has, once every command sent is answered.
    fn at(&self, n: i64) -> Option<(String, Setting)> {
        let state = self.state.lock().unwrap();
        state.timeline.iter().rev().find(|(from, ..)| *from <= n).map(|(_, dir, setting)| (dir.clone(), setting.clone()))
    }

    /// Whether segment `n` is made already, and small enough for `payable` bits.
    async fn payable(&self, n: i64, payable: Option<f64>) -> bool {
        let made = tokio::fs::metadata(self.file(n)).await;
        made.ok().zip(payable).is_some_and(|(file, bits)| (file.len() * 8) as f64 <= bits)
    }

    /// Its picture is made too slowly at this size.
    fn slowed(&self) {
        if let Some((.., setting)) = self.state.lock().unwrap().timeline.last() {
            SLOWED.lock().unwrap().insert(self.item, setting.size.0);
        }
    }

    fn ended(&self) -> Option<String> {
        self.state.lock().unwrap().ended.clone()
    }

    /// Asks for `setting` from segment `n` on, and waits for the segment it really starts at. False when it was refused.
    async fn change(&self, n: i64, setting: &Setting, dir: &str) -> bool {
        let line = {
            let mut state = self.state.lock().unwrap();
            let last = state.sent.back().map(|s| s.setting.clone()).or_else(|| state.timeline.last().map(|t| t.2.clone()));
            let Some(last) = last.filter(|last| last != setting) else { return state.ended.is_none() };
            let (line, answers) = setting.command(&last, n);
            state.sent.push_back(Sent { dir: dir.to_owned(), setting: setting.clone(), answers, from: n });
            line + "\n"
        };
        // A paused encoder answers nothing.
        self.pause(false);
        if self.stdin.lock().await.write_all(line.as_bytes()).await.is_err() {
            return false;
        }
        let since = Instant::now();
        while since.elapsed() < ANSWER {
            let (ended, answered) = {
                let state = self.state.lock().unwrap();
                (state.ended.is_some(), state.sent.is_empty())
            };
            if ended || answered {
                return !ended;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// An answer line of the encoder: the segment a command applies from, or why it does not.
    fn answer(&self, line: &str) {
        let Ok(value) = serde_json::from_str::<Value>(line) else { return };
        if let Some(at) = value["at"].as_f64() {
            let (now, mut speed) = (Instant::now(), self.speed.lock().unwrap());
            let (since, from) = speed.as_ref().map_or((now, at), |speed| (speed.since, speed.from));
            *speed = Some(Speed { since, from, seen: now, at });
            return;
        }
        let Some(ok) = value["ok"].as_bool() else { return };
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let Some(sent) = state.sent.front_mut() else { return };
        if !ok {
            state.ended.get_or_insert(format!("command refused: {}", value["error"]));
            return;
        }
        sent.from = sent.from.max(value["applies_from"].as_i64().unwrap_or(sent.from));
        sent.answers -= 1;
        if sent.answers == 0
            && let Some(done) = state.sent.pop_front()
        {
            // A later command for the same segment replaces the earlier one.
            state.timeline.retain(|(from, ..)| *from < done.from);
            state.timeline.push((done.from, done.dir, done.setting));
        }
    }
}

fn player(owner: &Owner) -> String {
    owner.session.as_deref().or(owner.device.as_deref()).unwrap_or_default().to_owned()
}

/// Whether the encoder may make the item: it has not failed on it.
pub fn takes(item: Uuid) -> bool {
    !REFUSED.lock().unwrap().contains(&item)
}

/// Whether the run of the player still has segments of an earlier setting to serve from segment `n` on: the rate decided
/// last has not been tried on the link yet.
pub fn settling(owner: &Owner, n: i64) -> bool {
    let run = RUNS.lock().unwrap().get(&player(owner)).cloned();
    run.is_some_and(|run| {
        let state = run.state.lock().unwrap();
        state.ended.is_none() && state.timeline.last().is_some_and(|(from, ..)| *from > n)
    })
}

/// Segment `n` and the cache folder it belongs to, from the player's run or a new one. None: ffmpeg makes it.
pub async fn segment(root: &Path, owner: Owner, mut spec: Spec, n: i64) -> laravel::Result<Option<(Vec<u8>, String)>> {
    spec.fit();
    spec.setting.filter = spec.filter();
    let player = player(&owner);
    let deciding = larafin_turns::turn(&DECIDING, player.clone()).await;
    let gap = (24.0 / spec.length).floor().max(1.0) as i64;
    let current = RUNS.lock().unwrap().get(&player).cloned();
    let mut kept = None;
    if let Some(run) = current.filter(|run| run.stable == spec.stable && run.item == spec.item && run.ended().is_none() && n >= run.start && n - run.written() <= gap) {
        *run.touched.lock().unwrap() = Instant::now();
        run.asked.store(n, Relaxed);
        run.pace(n);
        if !run.change(n, &spec.setting, &spec.dir).await {
            return Ok(refuse(&run, &player, &spec));
        }
        // Made at a higher rate than asked now: served if the reserve pays for it, else made again by a run that starts at it.
        let lighter = run.at(n).is_some_and(|(_, setting)| setting.total <= spec.setting.total);
        if lighter || run.payable(n, spec.payable).await {
            kept = Some(run);
        }
    }
    let mut run = match kept {
        Some(run) => run,
        None => match start(root, owner.clone(), &spec, n, &player).await {
            Ok(run) => run,
            Err(error) => {
                tracing::warn!(%error, "live encoder not started");
                if spec.setting.copy || !spec.plan.video.hardware() {
                    REFUSED.lock().unwrap().insert(spec.item);
                }
                return Ok(None);
            }
        },
    };
    drop(deciding);
    let (mut path, mut since) = (run.file(n), Instant::now());
    loop {
        if let Ok(bytes) = tokio::fs::read(&path).await {
            let dir = run.at(n).map_or(spec.dir, |(dir, _)| dir);
            return Ok(Some((bytes, dir)));
        }
        // Too slow at this size: made again from here at one the machine can make, before ffmpeg is called.
        if run.ended().is_some_and(|why| why == TOO_SLOW) && spec.fit() {
            run = start(root, owner.clone(), &spec, n, &player).await?;
            (path, since) = (run.file(n), Instant::now());
            continue;
        }
        // Stopped by a seek or by the player leaving: nothing failed.
        if !RUNS.lock().unwrap().get(&player).is_some_and(|now| Arc::ptr_eq(now, &run)) {
            return Err(laravel::abort(503));
        }
        if run.ended().is_some() || since.elapsed() > WAIT {
            return Ok(refuse(&run, &player, &spec));
        }
        *run.touched.lock().unwrap() = Instant::now();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// The run failed: its item is left to ffmpeg, which starts at the segment asked. A card that failed says nothing of the item: it
/// is made again in memory (`segment`).
fn refuse(run: &Arc<Run>, player: &str, spec: &Spec) -> Option<(Vec<u8>, String)> {
    run.end("no answer in time");
    tracing::warn!(item = %run.item, encoder = %spec.plan.video.encoder, why = run.ended(), "live encoder failed");
    if spec.setting.copy || !spec.plan.video.hardware() {
        REFUSED.lock().unwrap().insert(run.item);
    }
    forget(player, run);
    None
}

async fn start(root: &Path, owner: Owner, spec: &Spec, n: i64, player: &str) -> laravel::Result<Arc<Run>> {
    let dir = root.join(laravel::str::uuid().simple().to_string());
    tokio::fs::create_dir_all(&dir).await?;
    let mut child = Command::new(&spec.program)
        .arg(spec.job(n, &dir).to_string())
        .env("LD_LIBRARY_PATH", &spec.libraries)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take()).zip(child.stderr.take());
    let ((stdin, stdout), stderr) = pipes.ok_or_else(|| laravel::Error::msg("live encoder without pipes"))?;
    let run = Arc::new(Run {
        stable: spec.stable.clone(),
        owner: owner.clone(),
        item: spec.item,
        start: n,
        length: spec.length,
        dir,
        ext: if spec.plan.fmp4 { "mp4" } else { "ts" },
        pid: child.id().and_then(|id| Pid::from_raw(id as i32)),
        stdin: tokio::sync::Mutex::new(stdin),
        state: Mutex::new(State { timeline: vec![(n, spec.dir.clone(), spec.setting.clone())], ..Default::default() }),
        written: AtomicI64::new(n - 1),
        asked: AtomicI64::new(n),
        touched: Mutex::new(Instant::now()),
        paused: AtomicBool::new(false),
        speed: Mutex::default(),
    });
    let stale = RUNS.lock().unwrap().insert(player.to_owned(), run.clone());
    tracing::info!(segment = n, running = stale.is_some(), "live encoder started for a stream");
    if let Some(stale) = stale {
        stale.end("replaced");
    }
    // One encoding per playback session: an ffmpeg run of it ends too.
    laravel::task::spawn(async move { super::job::stop_commands(&owner).await });
    let answers = run.clone();
    laravel::task::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            answers.answer(&line);
        }
    });
    laravel::task::spawn(watch(player.to_owned(), run.clone(), child, stderr));
    Ok(run)
}

/// Follows a run to its end: its last error line, its pauses, and the minute without a request that stops it.
async fn watch(player: String, run: Arc<Run>, mut child: Child, stderr: tokio::process::ChildStderr) {
    let last = Arc::new(Mutex::new(String::new()));
    let kept = last.clone();
    laravel::task::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.starts_with("larafin-encoder:") {
                *kept.lock().unwrap() = line;
            }
        }
    });
    loop {
        tokio::select! {
            status = child.wait() => {
                if !status.is_ok_and(|s| s.success()) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let why = last.lock().unwrap().clone();
                    run.state.lock().unwrap().ended.get_or_insert(why);
                }
                break;
            }
            () = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
        if run.touched.lock().unwrap().elapsed() > IDLE {
            run.end("idle");
        }
        let (written, asked) = (run.written(), run.asked.load(Relaxed));
        let ahead = (written - asked) as f64 * run.length;
        run.pace(asked);
        // Under real time while the player waits for it. What is lost on the clock comes out of the player's reserve: half of it
        // may go before the size is given up, and nothing when there is none.
        let mut speed = run.speed.lock().unwrap();
        let copied = run.at(asked).is_some_and(|(_, setting)| setting.copy);
        if run.paused.load(Relaxed) || ahead > 0.0 || copied {
            *speed = None;
        } else if let Some(Speed { since, from, seen, at }) = &*speed {
            let (watched, made) = (seen.duration_since(*since).as_secs_f64(), at - from);
            let reserve = run.owner.device.as_deref().and_then(super::network::reserve).unwrap_or(0.0);
            // Judged over a segment's time at least: the encoder works by bursts.
            if watched >= run.length && watched - made > reserve / 2.0 {
                run.slowed();
                run.end(TOO_SLOW);
            }
        }
    }
    // A finished run keeps its last segments for the player; another one, or a stop, drops them.
    while run.ended().is_none() && run.touched.lock().unwrap().elapsed() < IDLE {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    if run.ended().is_none_or(|why| why == "idle" || why == "stopped" || why == "replaced") {
        forget(&player, &run);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    drop(tokio::fs::remove_dir_all(&run.dir).await);
}

/// Drops `run` unless a newer one of the player took its place.
fn forget(player: &str, run: &Arc<Run>) {
    let mut runs = RUNS.lock().unwrap();
    if runs.get(player).is_some_and(|now| Arc::ptr_eq(now, run)) {
        runs.remove(player);
    }
}

fn held(owner: &Owner) -> Vec<(String, Arc<Run>)> {
    RUNS.lock().unwrap().iter().filter(|(_, run)| owner.holds(&run.owner)).map(|(k, run)| (k.clone(), run.clone())).collect()
}

/// Ends the runs of `owner`.
pub fn stop(owner: &Owner) {
    for (player, run) in held(owner) {
        // The next playback tries the full size again: the machine may be less busy.
        SLOWED.lock().unwrap().remove(&run.item);
        run.end("stopped");
        forget(&player, &run);
    }
}

/// Whether a run of the play session is going.
pub fn active(session: &str) -> bool {
    !held(&Owner { device: None, session: Some(session.to_owned()) }).is_empty()
}

/// A ping or a report of `session` keeps its run going.
pub fn touch(session: &str) {
    for (_, run) in held(&Owner { device: None, session: Some(session.to_owned()) }) {
        *run.touched.lock().unwrap() = Instant::now();
    }
}
