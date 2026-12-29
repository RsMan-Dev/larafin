//! The keys the search engine answers for a listing, read back as rows in their order.
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use laravel::db::{self, Condition};
use laravel::str::Uuid;
use serde::Deserialize;

use crate::search::engine_driver;
use larafin_db::{Item, User};

/// Hashes the keys of `engine_page`: they are already random UUIDs, so a multiply-fold is enough and SipHash is wasted.
#[derive(Default)]
pub struct UuidHasher(u64);

impl UuidHasher {
    fn mix(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

impl std::hash::Hasher for UuidHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut block = [0u8; 8];
            block[..chunk.len()].copy_from_slice(chunk);
            self.mix(u64::from_le_bytes(block));
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.mix(n);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// `engine_keys` for a list that holds no playlist of its own; a restricted user's `visible` still applies.
pub async fn keys_without_playlists(user: &User, mut conds: Vec<Condition>, sorts: Vec<db::Order>, start: u64, limit: u64) -> laravel::Result<Option<(Vec<Uuid>, u64)>> {
    if engine_driver() != "embedded" { return Ok(None) }
    if crate::api_access::restricted(user) {
        conds.push(crate::api_access::visible_engine(user).await?);
    }
    let search = conds.into_iter().fold(Item::search(""), |search, c| search.filter(c));
    let search = sorts.into_iter().fold(search, |search, order| search.order_by(order));
    let hits: Hits = serde_json::from_value(search.limit(start.saturating_add(limit)).raw().await?)?;
    Ok(Some((hits.keys.into_iter().skip(start as usize).collect(), hits.total)))
}

/// The rows of `query` among `keys`, in the order of `keys`; a key without a row is skipped.
pub async fn in_key_order(query: db::Builder<Item>, keys: Vec<Uuid>) -> laravel::Result<Vec<Item>> {
    let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
    let mut items = query.filter(Item::id.is_in(keys)).get().await?;
    items.sort_by_key(|item| rank.get(&item.id).copied().unwrap_or(usize::MAX));
    Ok(items)
}

/// What the embedded engine answers for a search: the keys of the page and the matches in all.
#[derive(Deserialize)]
struct Hits {
    keys: Vec<Uuid>,
    total: u64,
}

#[cfg(test)]
mod tests {
    use std::hash::BuildHasher;

    use super::*;

    #[test]
    fn uuid_hasher_spreads_keys() {
        let build = BuildHasherDefault::<UuidHasher>::default();
        let keys: Vec<Uuid> = (1..=2u128).map(Uuid::from_u128).chain([Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef)]).collect();
        let rank: HashMap<Uuid, usize, BuildHasherDefault<UuidHasher>> = keys.iter().enumerate().map(|(n, key)| (*key, n)).collect();
        assert_eq!(rank.get(&Uuid::from_u128(1)), Some(&0));
        assert_eq!(rank.get(&Uuid::from_u128(2)), Some(&1));
        assert_eq!(rank.get(&keys[2]), Some(&2));
        let hashes: std::collections::HashSet<u64> = (0..10_000u128).map(|n| build.hash_one(Uuid::from_u128(n))).collect();
        assert_eq!(hashes.len(), 10_000);
    }
}
