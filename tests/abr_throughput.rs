//! The per-device throughput window in the cache: read at a stream's start, seeding its estimate until the first delivery
//! is measured. Runs on the default cache store (`memory` under the tests).

use std::time::{Duration, Instant};

use app::hls::abr::{self, Window};
use laravel::testing::prelude::*;

fn window(values: &[f64]) -> Window {
    let mut w = Window::default();
    for &v in values {
        w.push(v);
    }
    w
}

#[laravel::test]
async fn the_window_round_trips_through_the_cache(_app: Application) -> laravel::Result<()> {
    let stored = window(&[1e6, 2e6]);
    abr::write("abr-test-round-trip", &stored).await;
    assert_eq!(abr::load("abr-test-round-trip").await, Some(stored));
    Ok(())
}

#[laravel::test]
async fn a_new_stream_starts_from_the_stored_mean(_app: Application) -> laravel::Result<()> {
    abr::write("abr-test-start", &window(&[4e6, 6e6])).await;
    abr::start("abr-test-start");
    abr::prepare("abr-test-start").await;
    assert_eq!(abr::estimate("abr-test-start"), Some(5e6));
    abr::stop("abr-test-start");
    Ok(())
}

#[laravel::test]
async fn the_first_real_sample_overrides_the_stored_mean(_app: Application) -> laravel::Result<()> {
    abr::write("abr-test-override", &window(&[5e6])).await;
    abr::start("abr-test-override");
    abr::prepare("abr-test-override").await;
    assert_eq!(abr::estimate("abr-test-override"), Some(5e6), "seeded from the stored mean");
    // A 1 MB segment, its first body byte at t0, and the player's next request one second later: 8 Mbit/s, measured there.
    let t0 = Instant::now();
    abr::asked("abr-test-override", t0, 0, 3.0);
    abr::delivered("abr-test-override", 0, t0, 1_000_000);
    abr::asked("abr-test-override", t0 + Duration::from_secs(1), 1, 3.0);
    assert_eq!(abr::estimate("abr-test-override"), Some(8e6), "the delivery wins");
    abr::stop("abr-test-override");
    Ok(())
}
