//! The bitrate test: random bytes the client times to estimate its bandwidth.

use laravel::prelude::*;

use larafin_db::User;
use larafin_defaults::defaults;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitrateQuery {
    #[serde(default = "defaults::size::<102_400>")]
    size: usize,
}

/// Random bytes as Jellyfin sends: a proxy that compresses would make zeros look fast. Built once at the largest size,
/// not 1 MB repeated: a compressor's window would still find the repeats.
// A static: a constant buffer, built once and never changed, so the requests share it without a lock.
static BITRATE_BYTES: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| random_bytes(BITRATE_CACHED));

/// Sizes up to this one are cut from the buffer kept in memory; larger ones are drawn per request.
const BITRATE_CACHED: usize = 10_000_000;

fn random_bytes(size: usize) -> Vec<u8> {
    (0..size.div_ceil(16)).flat_map(|_| *laravel::str::uuid().as_bytes()).take(size).collect()
}

/// `GET /playback/bitrate_test`: `size` bytes (1 to 100 MB, as Jellyfin) the client times to estimate bandwidth.
pub async fn bitrate_test(Authenticated(_): Authenticated<User>, Query(query): Query<BitrateQuery>) -> laravel::Result<Vec<u8>> {
    let size = (1..=100_000_000).contains(&query.size).then_some(query.size).or_abort(400)?;
    Ok(if size <= BITRATE_CACHED { BITRATE_BYTES[..size].to_vec() } else { random_bytes(size) })
}
