//! The order of the hits: each segment's names and keys read once, the ranks of the text fields, and a search's sort keys.
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;
use std::sync::Arc;

use laravel::search::Kind;
use tantivy::columnar::{Column, StrColumn};
use tantivy::index::SegmentId;
use tantivy::{DocId, Searcher, SegmentReader};

use crate::schema::{KEY, NAME};
use crate::shard::Shard;

/// A segment's names, cleaned by `search_key`, and keys, by ordinal.
#[derive(Clone, Default)]
pub(crate) struct Decoded {
    pub(crate) names: Arc<Vec<Box<str>>>,
    pub(crate) keys: Arc<Vec<Box<str>>>,
    /// The text fields a search sorted by, decoded on that first sort: their texts only make the ranks.
    pub(crate) sorted: HashMap<String, Arc<Vec<Box<str>>>>,
    /// Each sorted text field's rank by ordinal, among the texts of all live segments: valid while they are the same.
    pub(crate) ranks: HashMap<String, Arc<Vec<u32>>>,
}

/// One value of a sort key: the score, or a field of a document.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub(crate) enum Cell {
    Int(Option<i64>),
    Float(Option<f64>),
    Text(Option<u32>),
}

/// A value of a sort key, where a descending value sorts first in the collector, which takes the largest first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Key {
    pub(crate) value: Cell,
    pub(crate) descending: bool,
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let order = self.value.partial_cmp(&other.value)?;
        Some(if self.descending { order } else { order.reverse() })
    }
}

/// The collector's sort key: the score, then each order's values, then the key, smallest first.
pub(crate) type Rank = (u32, u8, Vec<Key>, Reverse<(u64, u64)>);

/// A field to order by, read from each segment's fast fields.
#[derive(Clone)]
pub(crate) struct Sorted {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) descending: bool,
}

pub(crate) enum Reader {
    Int(Column<i64>),
    Float(Column<f64>),
    Text(StrColumn, Arc<Vec<u32>>),
}

/// The names of a segment by ordinal, read in one pass: a lookup per hit would decode a dictionary block each time.
pub(crate) fn decode(segment: &SegmentReader, field: &str) -> Arc<Vec<Box<str>>> {
    Arc::new(segment.fast_fields().str(field).ok().flatten().map(|column| decode_column(&column)).unwrap_or_default())
}

fn decode_column(column: &StrColumn) -> Vec<Box<str>> {
    let mut out = Vec::with_capacity(column.num_terms());
    if let Ok(mut names) = column.dictionary().stream() {
        while names.advance() {
            out.push(String::from_utf8_lossy(names.key()).into());
        }
    }
    out
}

/// The names of each segment `searcher` reads, decoded on their first search; the merged-away segments are dropped.
/// Ranks are kept only while the segments stay the same: a segment that comes or goes changes every rank.
pub(crate) fn segment_names(shard: &Shard, searcher: &Searcher, sorted: &[Sorted]) -> laravel::Result<HashMap<SegmentId, Decoded>> {
    let mut cache = shard.names.lock().map_err(|_| laravel::Error::msg("the embedded search names are poisoned"))?;
    let segments = searcher.segment_readers();
    let same = segments.len() == cache.len() && segments.iter().all(|segment| cache.contains_key(&segment.segment_id()));
    let fields: Vec<&str> = sorted.iter().filter(|sorted| matches!(sorted.kind, Kind::Text | Kind::Id)).map(|sorted| sorted.name.as_str()).collect();
    let mut live: HashMap<SegmentId, Decoded> = segments
        .iter()
        .map(|segment| {
            let id = segment.segment_id();
            let mut decoded = cache.get(&id).cloned().unwrap_or_else(|| Decoded { names: decode(segment, NAME), keys: decode(segment, KEY), ..Decoded::default() });
            if !same {
                decoded.ranks.clear();
            }
            for field in &fields {
                decoded.sorted.entry(field.to_string()).or_insert_with(|| decode(segment, field));
            }
            (id, decoded)
        })
        .collect();
    for field in &fields {
        if live.values().any(|decoded| !decoded.ranks.contains_key(*field)) {
            for (id, ranks) in text_ranks(&live, field) {
                if let Some(decoded) = live.get_mut(&id) {
                    decoded.ranks.insert(field.to_string(), ranks);
                }
            }
        }
    }
    *cache = live.clone();
    Ok(live)
}

/// Each segment's ranks for a text field: the position of its text among the distinct texts of all `live` segments,
/// so equal texts share a rank and a smaller text has a smaller one.
fn text_ranks(live: &HashMap<SegmentId, Decoded>, field: &str) -> Vec<(SegmentId, Arc<Vec<u32>>)> {
    let mut all: Vec<&str> = live.values().filter_map(|decoded| decoded.sorted.get(field)).flat_map(|texts| texts.iter().map(|text| &**text)).collect();
    all.sort_unstable();
    all.dedup();
    live.iter()
        .map(|(id, decoded)| {
            let ranks = decoded.sorted.get(field).map_or_else(Vec::new, |texts| texts.iter().map(|text| all.binary_search(&&**text).unwrap_or_else(|at| at) as u32).collect());
            (*id, Arc::new(ranks))
        })
        .collect()
}

/// Jellyfin's `score` for a name the index holds already cleaned by `search_key`, without its allocations.
pub(crate) fn name_rank(name: &str, key: &str) -> u8 {
    // A whole word ends the key: at the end of the name or before a space, so `king` ranks `The Lion King` above `Kingdom`.
    let whole = |at: usize| name[at + key.len()..].is_empty() || name[at + key.len()..].starts_with(' ');
    if name == key {
        100
    } else if name.starts_with(key) && whole(0) {
        80
    } else if name.match_indices(key).any(|(at, _)| name[..at].ends_with(' ') && whole(at)) {
        75
    } else if name.starts_with(key) {
        70
    } else {
        50
    }
}

pub(crate) fn open(segment: &SegmentReader, sorted: &Sorted, decoded: Option<&Decoded>) -> Option<Reader> {
    let fields = segment.fast_fields();
    Some(match sorted.kind {
        Kind::Text | Kind::Id => Reader::Text(fields.str(&sorted.name).ok()??, decoded?.ranks.get(&sorted.name)?.clone()),
        Kind::Float => Reader::Float(fields.f64(&sorted.name).ok()?),
        Kind::Integer | Kind::Bool | Kind::Timestamp | Kind::Date => Reader::Int(fields.i64(&sorted.name).ok()?),
    })
}

pub(crate) fn cell(reader: Option<&Reader>, doc: DocId) -> Cell {
    match reader {
        Some(Reader::Int(column)) => Cell::Int(column.first(doc)),
        Some(Reader::Float(column)) => Cell::Float(column.first(doc)),
        Some(Reader::Text(column, ranks)) => Cell::Text(column.ords().first(doc).and_then(|ord| ranks.get(ord as usize)).copied()),
        None => Cell::Int(None),
    }
}
