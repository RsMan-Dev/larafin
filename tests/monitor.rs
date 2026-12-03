use std::time::{Duration, Instant};

use app::monitor::{Pending, SETTLE};
use laravel::str::Uuid;

#[test]
fn a_burst_is_scanned_once_after_the_folders_have_been_quiet() {
    let (library, start) = (Uuid::from_u128(1), Instant::now());
    let mut pending = Pending::default();
    pending.touch(library, start);
    pending.touch(library, start + Duration::from_secs(10));
    let last = start + Duration::from_secs(10);
    assert!(pending.due(last + SETTLE - Duration::from_secs(1)).is_empty());
    assert_eq!(pending.due(last + SETTLE), vec![library]);
    assert!(pending.due(last + Duration::from_secs(600)).is_empty());
}

#[test]
fn libraries_settle_independently() {
    let (first, second, start) = (Uuid::from_u128(1), Uuid::from_u128(2), Instant::now());
    let mut pending = Pending::default();
    pending.touch(first, start);
    pending.touch(second, start + Duration::from_secs(30));
    assert_eq!(pending.due(start + SETTLE), vec![first]);
    assert_eq!(pending.due(start + Duration::from_secs(30) + SETTLE), vec![second]);
}
