use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use laravel::container::Inject;
use larafin_link::Links;

use super::process::start;
use super::registry::{Runs, player};
use super::run::Run;
use super::spec::Spec;
use super::timing::{TOO_SLOW, WAIT};
use crate::job::Owner;

/// Segment `n` and the cache folder it belongs to, from the player's run or a new one. None: ffmpeg makes it.
pub(crate) async fn segment(root: &Path, owner: Owner, mut spec: Spec, n: i64, links: Inject<Links>) -> laravel::Result<Option<(Vec<u8>, String)>> {
    let runs = laravel::resolve::<Runs>().await?;
    spec.fit(&runs);
    spec.setting.filter = spec.filter();
    let player = player(&owner);
    let deciding = larafin_turns::turn(&runs.deciding, player.clone()).await;
    let gap = (24.0 / spec.length).floor().max(1.0) as i64;
    let current = runs.runs.lock().unwrap().get(&player).cloned();
    let mut kept = None;
    if let Some(run) = current.filter(|run| run.stable == spec.stable && run.item == spec.item && run.ended().is_none() && n >= run.start && n - run.written() <= gap) {
        *run.touched.lock().unwrap() = Instant::now();
        run.asked.store(n, Relaxed);
        run.pace(n);
        if !run.change(n, &spec.setting, &spec.dir).await {
            return Ok(refuse(&runs, &run, &player, &spec));
        }
        // Made at a higher rate than asked now: served if the reserve pays for it, or if it still comes sooner than made again
        // by a run that starts at it.
        let lighter = run.at(n).is_some_and(|(_, setting)| setting.total <= spec.setting.total);
        if lighter || run.worth_serving(n, &spec).await {
            kept = Some(run);
        }
    }
    let mut run = match kept {
        Some(run) => run,
        None => match start(root, owner.clone(), &spec, n, &player, links.clone()).await {
            Ok(run) => run,
            Err(error) => {
                tracing::warn!(%error, "live encoder not started");
                if spec.setting.copy || !spec.plan.video.hardware() {
                    runs.refused.lock().unwrap().insert(spec.item);
                }
                return Ok(None);
            }
        },
    };
    drop(deciding);
    let (mut path, mut since) = (run.file(n), Instant::now());
    loop {
        if let Ok(bytes) = tokio::fs::read(&path).await {
            if n == run.start {
                run.opened.get_or_init(|| run.began.elapsed());
            }
            let dir = run.at(n).map_or(spec.dir, |(dir, _)| dir);
            return Ok(Some((bytes, dir)));
        }
        // Too slow at this size: made again from here at one the machine can make, before ffmpeg is called.
        if run.ended().is_some_and(|why| why == TOO_SLOW) && spec.fit(&runs) {
            run = start(root, owner.clone(), &spec, n, &player, links.clone()).await?;
            (path, since) = (run.file(n), Instant::now());
            continue;
        }
        // Stopped by a seek or by the player leaving: nothing failed.
        if !runs.runs.lock().unwrap().get(&player).is_some_and(|now| Arc::ptr_eq(now, &run)) {
            return Err(laravel::abort(503));
        }
        if run.ended().is_some() || since.elapsed() > WAIT {
            return Ok(refuse(&runs, &run, &player, &spec));
        }
        *run.touched.lock().unwrap() = Instant::now();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// The run failed: its item is left to ffmpeg, which starts at the segment asked. A card that failed says nothing of the item: it
/// is made again in memory (`segment`).
fn refuse(runs: &Runs, run: &Arc<Run>, player: &str, spec: &Spec) -> Option<(Vec<u8>, String)> {
    run.end("no answer in time");
    tracing::warn!(item = %run.item, encoder = %spec.plan.video.encoder, why = run.ended(), "live encoder failed");
    if spec.setting.copy || !spec.plan.video.hardware() {
        runs.refused.lock().unwrap().insert(run.item);
    }
    runs.forget(player, run);
    None
}
