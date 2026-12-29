//! What the adaptive bitrate keeps of a device's link: read at a stream's start, seeding its estimate until the first delivery
//! is measured.

use std::time::{Duration, Instant};

use larafin_link::Links;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_new_stream_starts_from_the_links_last_samples(_app: Application) -> laravel::Result<()> {
    let links = Links::default();
    let device = "abr-test-start";
    links.record(device, 4e6).await;
    links.record(device, 6e6).await;
    links.devices.start(device);
    links.seed_from_link(device).await;
    // The harmonic mean of 4 and 6.
    assert!(links.devices.estimate(device).is_some_and(|bps| (bps - 4.8e6).abs() < 1.0));
    links.stop(device);
    Ok(())
}

#[laravel::test]
async fn the_first_real_sample_overrides_the_kept_link(_app: Application) -> laravel::Result<()> {
    let links = Links::default();
    let device = "abr-test-override";
    links.record(device, 5e6).await;
    links.devices.start(device);
    links.seed_from_link(device).await;
    assert!(links.devices.estimate(device).is_some_and(|bps| (bps - 5e6).abs() < 1.0), "seeded from the kept link");
    // A 1 MB segment, its first body byte at t0, and the player's next request one second later: 8 Mbit/s, measured there.
    let t0 = Instant::now();
    links.devices.asked(device, t0, 0, 3.0);
    links.devices.delivered(device, 0, t0, 1_000_000);
    links.devices.asked(device, t0 + Duration::from_secs(1), 1, 3.0);
    assert_eq!(links.devices.estimate(device), Some(8e6), "the delivery wins");
    links.stop(device);
    Ok(())
}
