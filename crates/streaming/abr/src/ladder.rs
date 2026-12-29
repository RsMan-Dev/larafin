//! The rungs. Rung `k` is `BASE * STEP^k` bit/s, so that the caches of a rung are reused. The decisions pick only every
//! `DECISION_STRIDE`-th rung: Apple's HLS authoring guide asks for adjacent variants 1.5-2x apart, and each change costs a
//! restart, so a 10 % step would pay it on every small buffer move (1.1^5 = 1.61).

/// The first rung, bit/s, and the ladder's step.
const BASE: f64 = 300_000.0;
const STEP: f64 = 1.1;
/// The top rung `index_under` searches: 5.7e13 bit/s, past any link. It bounds a non-finite estimate: `rate` saturates there,
/// and an unbounded search would never end.
const TOP_RUNG: i64 = 200;
/// Fine rungs per decision rung.
pub const DECISION_STRIDE: i64 = 5;
/// The ratio between two adjacent fine rungs.
pub const RUNG_STEP: f64 = STEP;

/// The bitrate of rung `k`, in bit/s.
pub fn rate(k: i64) -> i64 {
    (BASE * STEP.powi(k as i32)).round() as i64
}

/// The highest rung whose rate is at most `bps`, up to `TOP_RUNG`; the first one when none is.
pub fn index_under(bps: i64) -> i64 {
    if bps < rate(0) {
        return 0;
    }
    let mut k = ((bps as f64 / BASE).ln() / STEP.ln()).floor().clamp(0.0, TOP_RUNG as f64) as i64;
    while k > 0 && rate(k) > bps {
        k -= 1;
    }
    while k < TOP_RUNG && rate(k + 1) <= bps {
        k += 1;
    }
    k
}

/// How many decision rungs there are up to `client`: every `DECISION_STRIDE`-th fine rung, and `client` itself. BOLA's
/// parameters count its levels by this.
pub fn levels(client: i64) -> usize {
    (0..=client).filter(|k| k % DECISION_STRIDE == 0 || *k == client).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_is_geometric_from_the_floor() {
        assert_eq!(rate(0), 300_000);
        assert_eq!(rate(1), 330_000);
        assert_eq!(index_under(330_000), 1);
        assert_eq!(index_under(329_999), 0);
        assert_eq!(index_under(100), 0);
        for k in 0..40 {
            assert_eq!(index_under(rate(k)), k);
        }
    }

    #[test]
    fn an_absurd_estimate_is_bounded_not_a_hang() {
        // A fit's `8 / slope` can be infinite or past i64: the search still ends, at the top rung.
        assert_eq!(index_under(i64::MAX), TOP_RUNG);
        assert_eq!(index_under(i64::MAX / 2), TOP_RUNG);
        assert!(index_under(9_000_000) < TOP_RUNG);
    }
}
