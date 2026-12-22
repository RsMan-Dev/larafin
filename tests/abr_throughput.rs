//! What the adaptive bitrate keeps of a device's link: read at a stream's start, seeding its estimate until the first delivery
//! is measured.

use std::time::{Duration, Instant};

use app::hls::abr;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_new_stream_starts_from_the_links_last_samples(_app: Application) -> laravel::Result<()> {
    let device = "abr-test-start";
    abr::record(device, 4e6).await;
    abr::record(device, 6e6).await;
    abr::start(device);
    abr::prepare(device).await;
    // The harmonic mean of 4 and 6.
    assert!(abr::estimate(device).is_some_and(|bps| (bps - 4.8e6).abs() < 1.0));
    abr::stop(device);
    Ok(())
}

#[laravel::test]
async fn the_first_real_sample_overrides_the_kept_link(_app: Application) -> laravel::Result<()> {
    let device = "abr-test-override";
    abr::record(device, 5e6).await;
    abr::start(device);
    abr::prepare(device).await;
    assert!(abr::estimate(device).is_some_and(|bps| (bps - 5e6).abs() < 1.0), "seeded from the kept link");
    // A 1 MB segment, its first body byte at t0, and the player's next request one second later: 8 Mbit/s, measured there.
    let t0 = Instant::now();
    abr::asked(device, t0, 0, 3.0);
    abr::delivered(device, 0, t0, 1_000_000);
    abr::asked(device, t0 + Duration::from_secs(1), 1, 3.0);
    assert_eq!(abr::estimate(device), Some(8e6), "the delivery wins");
    abr::stop(device);
    Ok(())
}
