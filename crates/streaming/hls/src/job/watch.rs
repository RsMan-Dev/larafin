use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use laravel::container::Inject;

use super::run::{IDLE, Job};
use super::state::Jobs;

/// Keeps a job and its segments until a minute passes without a request, pausing ffmpeg when throttled.
pub(crate) async fn watch(jobs: Inject<Jobs>, key: String, job: Arc<Job>, length: f64, throttle: Option<f64>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if !jobs.jobs.lock().unwrap().get(&key).is_some_and(|j| Arc::ptr_eq(j, &job)) {
            // Stopped by a seek or by the player.
            return;
        }
        job.reap().await;
        if job.touched.lock().unwrap().elapsed() > IDLE {
            job.kill().await;
            break;
        }
        // TranscodingThrottler: paused while the encoded part runs `delay` seconds past the asked one.
        if let Some(delay) = throttle {
            let ahead = (job.written() - job.asked.load(Relaxed)) as f64 * length;
            let pause = ahead >= delay;
            if pause != job.paused.load(Relaxed) {
                job.set_paused(pause).await;
            }
        }
        if job.degrade().await {
            break;
        }
    }
    jobs.forget(&key, &job);
}
