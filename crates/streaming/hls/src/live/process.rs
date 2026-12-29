use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use laravel::container::Inject;
use larafin_link::Links;
use rustix::process::Pid;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use super::registry::Runs;
use super::run::{Run, Speed, State};
use super::spec::Spec;
use super::timing::{IDLE, TOO_SLOW};
use crate::job::{Jobs, Owner};

pub(crate) async fn start(root: &Path, owner: Owner, spec: &Spec, n: i64, player: &str, links: Inject<Links>) -> laravel::Result<Arc<Run>> {
    let runs = laravel::resolve::<Runs>().await?;
    let jobs = laravel::resolve::<Jobs>().await?;
    let dir = root.join(laravel::str::uuid().simple().to_string());
    tokio::fs::create_dir_all(&dir).await?;
    let began = Instant::now();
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
        began,
        opened: OnceLock::new(),
    });
    let stale = runs.runs.lock().unwrap().insert(player.to_owned(), run.clone());
    tracing::info!(segment = n, running = stale.is_some(), "live encoder started for a stream");
    if let Some(stale) = stale {
        stale.end("replaced");
    }
    // One encoding per playback session: an ffmpeg run of it ends too.
    laravel::task::spawn(async move { jobs.stop_commands(&owner).await });
    let answers = run.clone();
    laravel::task::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            answers.answer(&line);
        }
    });
    laravel::task::spawn(watch(player.to_owned(), run.clone(), child, stderr, links, runs));
    Ok(run)
}

/// Follows a run to its end: its last error line, its pauses, and the minute without a request that stops it.
async fn watch(player: String, run: Arc<Run>, mut child: Child, stderr: tokio::process::ChildStderr, links: Inject<Links>, runs: Inject<Runs>) {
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
            let reserve = run.owner.device.as_deref().and_then(|device| links.reserve(device)).unwrap_or(0.0);
            // Judged over a segment's time at least: the encoder works by bursts.
            if watched >= run.length && watched - made > reserve / 2.0 {
                if let Some(width) = run.slowed_width() {
                    runs.slowed.lock().unwrap().insert(run.item, width);
                }
                run.end(TOO_SLOW);
            }
        }
    }
    // A finished run keeps its last segments for the player; another one, or a stop, drops them.
    while run.ended().is_none() && run.touched.lock().unwrap().elapsed() < IDLE {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    if run.ended().is_none_or(|why| why == "idle" || why == "stopped" || why == "replaced") {
        runs.forget(&player, &run);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    drop(tokio::fs::remove_dir_all(&run.dir).await);
}
