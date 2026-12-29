//! A search and its filters as tantivy queries, and the hits a search returns from its shard.
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Bound;
use std::sync::Arc;

use laravel::search::{Expression, Filter, Hits, Index, Kind, Operator, Search};
use serde_json::Value as Json;
use tantivy::collector::{Count, TopDocs};
use tantivy::columnar::{Column, StrColumn};
use tantivy::index::SegmentId;
use tantivy::query::{AllQuery, BooleanQuery, ConstScoreQuery, EnableScoring, ExistsQuery, Explanation, Occur, Query, RangeQuery, Scorer, TermQuery, TermSetQuery, Weight};
use tantivy::schema::{Field as TantivyField, IndexRecordOption, Schema};
use tantivy::{DocId, DocSet, Score, Searcher, SegmentReader, TERMINATED, Term};

use crate::facets::facet_distribution;
use crate::fuzzy::Fuzzy;
use crate::ranking::{Key, Rank, Reader, Sorted, cell, name_rank, open, segment_names};
use crate::schema::{KEY, KEY_HIGH, KEY_LOW, NAME, column, text_name};
use crate::shard::{Shard, commit};
use crate::text::{search_key, words};

/// The framework's default window when a search has no limit.
const DEFAULT_LIMIT: u64 = 1_000;
/// Text fields matched by prefix or exact term only: their dictionaries are large, a typo there matches too much.
const EXACT_FIELDS: [&str; 2] = ["suffixes", "sort_name"];

/// A word matched without a typo outweighs any typo match, which scores at most 10 per letter of the word.
const EXACT: i32 = 1000;

/// The term of a value in a field of `kind`, as the index stores it.
fn term(field: TantivyField, kind: Kind, value: &Json) -> laravel::Result<Term> {
    let mismatch = || laravel::Error::msg(format!("the value {value} doesn't fit a field of kind {kind:?}"));
    Ok(match kind {
        Kind::Text | Kind::Id => Term::from_field_text(field, value.as_str().ok_or_else(mismatch)?),
        Kind::Float => Term::from_field_f64(field, value.as_f64().ok_or_else(mismatch)?),
        Kind::Bool => Term::from_field_i64(field, i64::from(value.as_bool().ok_or_else(mismatch)?)),
        Kind::Integer | Kind::Timestamp | Kind::Date => Term::from_field_i64(field, value.as_i64().ok_or_else(mismatch)?),
    })
}

fn all_except(query: Box<dyn Query>) -> Box<dyn Query> {
    Box::new(BooleanQuery::new(vec![(Occur::Must, Box::new(AllQuery)), (Occur::MustNot, query)]))
}

/// A comparison as a query. Negations (`ne`, `not_in`) keep a document without the field, as the
/// other engines do, and an array matches when one of its values does.
fn filter_query(index: &Index, schema: &Schema, filter: &Filter) -> laravel::Result<Box<dyn Query>> {
    let (name, kind, _, _) = column(index, &filter.field)?;
    let field = schema.get_field(&name)?;
    let exists = || -> Box<dyn Query> { Box::new(ExistsQuery::new(name.clone(), false)) };
    let negated = |query: Box<dyn Query>| all_except(query);
    let terms = |value: &Json| -> laravel::Result<Vec<Term>> {
        value.as_array().map_or_else(|| Ok(vec![term(field, kind, value)?]), |values| values.iter().map(|value| term(field, kind, value)).collect())
    };
    // A few terms are looked up one by one: TermSetQuery builds an FST and walks the field's whole dictionary per segment.
    let in_set = |value: &Json| -> laravel::Result<Box<dyn Query>> {
        let terms = terms(value)?;
        if terms.len() > 256 {
            return Ok(Box::new(TermSetQuery::new(terms)));
        }
        Ok(Box::new(BooleanQuery::new(terms.into_iter().map(|term| (Occur::Should, Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>)).collect())))
    };
    Ok(match (filter.operator, &filter.value) {
        (Operator::Eq, Json::Null) => all_except(exists()),
        (Operator::Ne, Json::Null) => exists(),
        (Operator::Eq, value) => Box::new(TermQuery::new(term(field, kind, value)?, IndexRecordOption::Basic)),
        (Operator::Ne, value) => negated(Box::new(TermQuery::new(term(field, kind, value)?, IndexRecordOption::Basic))),
        (Operator::Lt, value) => Box::new(RangeQuery::new(Bound::Unbounded, Bound::Excluded(term(field, kind, value)?))),
        (Operator::Le, value) => Box::new(RangeQuery::new(Bound::Unbounded, Bound::Included(term(field, kind, value)?))),
        (Operator::Gt, value) => Box::new(RangeQuery::new(Bound::Excluded(term(field, kind, value)?), Bound::Unbounded)),
        (Operator::Ge, value) => Box::new(RangeQuery::new(Bound::Included(term(field, kind, value)?), Bound::Unbounded)),
        (Operator::In, value) => in_set(value)?,
        (Operator::NotIn, value) => negated(in_set(value)?),
        _ => return Err(laravel::Error::msg(format!("the embedded engine has no `{:?}` comparison", filter.operator))),
    })
}

/// A word's documents per segment, with their best score, as the dictionary walk found them.
#[derive(Clone, Debug)]
struct WordHits(Arc<HashMap<SegmentId, SegmentHits>>);
type SegmentHits = Arc<[(DocId, Score)]>;

impl Query for WordHits {
    fn weight(&self, _: EnableScoring<'_>) -> tantivy::Result<Box<dyn Weight>> {
        Ok(Box::new(self.clone()))
    }
}

impl WordHits {
    fn segment(&self, reader: &SegmentReader) -> Arc<[(DocId, Score)]> {
        self.0.get(&reader.segment_id()).cloned().unwrap_or_else(|| Arc::from([]))
    }
}

impl Weight for WordHits {
    fn scorer(&self, reader: &SegmentReader, boost: Score) -> tantivy::Result<Box<dyn Scorer>> {
        Ok(Box::new(HitScorer { hits: self.segment(reader), at: 0, boost }))
    }

    fn explain(&self, reader: &SegmentReader, doc: DocId) -> tantivy::Result<Explanation> {
        let hits = self.segment(reader);
        let hit = hits.binary_search_by_key(&doc, |hit| hit.0).map_err(|_| tantivy::TantivyError::InvalidArgument(format!("document {doc} does not match")))?;
        Ok(Explanation::new("word distance score", hits[hit].1))
    }
}

struct HitScorer {
    hits: Arc<[(DocId, Score)]>,
    at: usize,
    boost: Score,
}

impl DocSet for HitScorer {
    fn advance(&mut self) -> DocId {
        self.at += 1;
        self.doc()
    }

    fn doc(&self) -> DocId {
        self.hits.get(self.at).map_or(TERMINATED, |hit| hit.0)
    }

    fn size_hint(&self) -> u32 {
        self.hits.len() as u32
    }
}

impl Scorer for HitScorer {
    fn score(&mut self) -> Score {
        self.hits[self.at].1 * self.boost
    }
}

/// Each word must match some text field, or half of them from three words on. The last word is a prefix; the
/// typos allowed grow with its length. A word takes its best term: a word matched exactly outweighs any typo, the
/// fewer typos rank next, and for the last word the shorter the suffix the better. The terms come from `Fuzzy`, not
/// `FuzzyTermQuery`, because the score needs each term's distance.
fn text_query(index: &Index, schema: &Schema, searcher: &Searcher, words: &[String]) -> laravel::Result<Box<dyn Query>> {
    let fields = index.fields.iter().filter(|field| field.text.is_some()).map(|field| Ok((schema.get_field(&text_name(field.name))?, !EXACT_FIELDS.contains(&field.name)))).collect::<laravel::Result<Vec<_>>>()?;
    let last = words.len() - 1;
    let mut per_word: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let prefix = at == last;
        let typos: u8 = match word.chars().count() {
            0..=4 => 0,
            5..=8 => 1,
            _ => 2,
        };
        let length = word.chars().count() as i32;
        let (exact, fuzzy) = (Fuzzy::new(word, 0, prefix), Fuzzy::new(word, typos, prefix));
        let mut segments = HashMap::new();
        for segment in searcher.segment_readers() {
            let mut hits: Vec<(DocId, Score)> = Vec::new();
            for &(field, fuzzy_field) in &fields {
                let automaton = if fuzzy_field { &fuzzy } else { &exact };
                let inverted = segment.inverted_index(field)?;
                let mut stream = inverted.terms().search(automaton).into_stream()?;
                while stream.advance() {
                    let key = stream.key();
                    let Some(distance) = automaton.distance(key) else { continue };
                    let suffix = if prefix { (String::from_utf8_lossy(key).chars().count() as i32 - length).clamp(0, 9) } else { 0 };
                    let score = if distance == 0 { EXACT + 10 * length - suffix } else { 10 * length - 10 * i32::from(distance) - suffix };
                    // The walk already holds the term's postings address: reading them here spares a second dictionary lookup.
                    let mut postings = inverted.read_postings_from_terminfo(stream.value(), IndexRecordOption::Basic)?;
                    while postings.doc() != TERMINATED {
                        hits.push((postings.doc(), score as Score));
                        postings.advance();
                    }
                }
            }
            // Best score first within a document, so `dedup_by_key` keeps it.
            hits.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
            hits.dedup_by_key(|hit| hit.0);
            segments.insert(segment.segment_id(), Arc::from(hits));
        }
        per_word.push((Occur::Should, Box::new(WordHits(Arc::new(segments))) as Box<dyn Query>));
    }
    let required = if words.len() < 3 { words.len() } else { words.len().div_ceil(2) };
    Ok(Box::new(BooleanQuery::with_minimum_required_clauses(per_word, required)))
}

fn query(index: &Index, schema: &Schema, searcher: &Searcher, search: &Search) -> laravel::Result<Box<dyn Query>> {
    let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    let words = words(&search.terms);
    if !words.is_empty() {
        clauses.push((Occur::Must, text_query(index, schema, searcher, &words)?));
    }
    for filter in &search.filters {
        clauses.push((Occur::Must, Box::new(ConstScoreQuery::new(filter_query(index, schema, filter)?, 0.0))));
    }
    if let Some(expression) = &search.expression {
        clauses.push((Occur::Must, Box::new(ConstScoreQuery::new(expression_query(index, schema, expression)?, 0.0))));
    }
    Ok(if clauses.is_empty() { Box::new(AllQuery) } else { Box::new(BooleanQuery::new(clauses)) })
}

/// A search's `&`, `|` and `!` tree: `All` holds when each part does, `Any` when one does.
fn expression_query(index: &Index, schema: &Schema, expression: &Expression) -> laravel::Result<Box<dyn Query>> {
    let parts = |items: &[Expression], occur: Occur| -> laravel::Result<Box<dyn Query>> {
        let clauses = items.iter().map(|item| Ok((occur, expression_query(index, schema, item)?))).collect::<laravel::Result<Vec<_>>>()?;
        Ok(Box::new(BooleanQuery::new(clauses)))
    };
    Ok(match expression {
        Expression::Filter(filter) => filter_query(index, schema, filter)?,
        // An empty `All` holds for every document and an empty `Any` for none, as the framework reads them.
        Expression::All(items) if items.is_empty() => Box::new(AllQuery),
        Expression::All(items) => parts(items, Occur::Must)?,
        Expression::Any(items) => parts(items, Occur::Should)?,
        _ => return Err(laravel::Error::msg("the embedded engine has no such expression")),
    })
}

/// The keys and the total of a search, with the same keys and total as the response, which the framework's `raw()` returns.
fn hits(keys: Vec<Json>, total: u64, distribution: Option<Json>) -> Hits {
    let mut raw = serde_json::json!({ "keys": keys, "total": total });
    if let Some(distribution) = distribution {
        raw["facetDistribution"] = distribution;
    }
    Hits::new(keys, total).raw(raw)
}

/// The hits of `search` in the shard of its index, which is missing until the index is first written.
pub(crate) fn search_shard(shard: Option<Arc<Shard>>, index: &Index, search: &Search) -> laravel::Result<Hits> {
    let Some(shard) = shard else { return Ok(hits(Vec::new(), 0, None)) };
    commit(&shard)?;
    let schema = shard.index.schema();
    let searcher = shard.reader.searcher();
    let query = query(index, &schema, &searcher, search)?;
    let key = search_key(&search.terms);
    let sorted: Vec<Sorted> = search
        .sort
        .iter()
        .map(|sort| column(index, &sort.field).map(|(name, kind, _, _)| Sorted { name, kind, descending: sort.descending }))
        .collect::<laravel::Result<_>>()?;
    let names = segment_names(&shard, &searcher, &sorted)?;
    let ranked = sorted.is_empty();
    // A window wider than the index holds nothing more: tantivy sizes its heap by the limit.
    let limit = search.limit.unwrap_or(DEFAULT_LIMIT).min(searcher.num_docs());
    let count = Count;
    // The facets count every match, not the window: a `limit` of 0 still gets them.
    let distribution = match search.options.get("facets") {
        Some(fields) => Some(facet_distribution(index, &schema, &searcher, query.as_ref(), &serde_json::from_value::<Vec<String>>(fields.clone())?)?),
        None => None,
    };
    if limit == 0 {
        let total = searcher.search(&query, &count)?;
        return Ok(hits(Vec::new(), total as u64, distribution));
    }
    let segments = names.clone();
    let top = TopDocs::with_limit(limit as usize).and_offset(search.offset as usize).tweak_score(move |segment: &SegmentReader| {
        let fields = segment.fast_fields();
        let column = fields.str(NAME).ok().flatten().filter(|_| ranked);
        let decoded = segments.get(&segment.segment_id()).map(|decoded| decoded.names.clone()).unwrap_or_default();
        let (high, low) = (fields.u64(KEY_HIGH).ok(), fields.u64(KEY_LOW).ok());
        let readers: Vec<Option<Reader>> = sorted.iter().map(|sorted| open(segment, sorted, segments.get(&segment.segment_id()))).collect();
        let (key, sorted) = (key.clone(), sorted.clone());
        move |doc: DocId, score: f32| {
            let matched = if ranked { score.round() as u32 } else { 0 };
            let rank = column.as_ref().map_or(0, |column| column.ords().first(doc).and_then(|ord| decoded.get(ord as usize)).map_or(50, |name| name_rank(name, &key)));
            let order = sorted.iter().zip(&readers).map(|(sorted, reader)| Key { value: cell(reader.as_ref(), doc), descending: sorted.descending }).collect();
            let half = |column: &Option<Column<u64>>| column.as_ref().and_then(|column| column.first(doc)).unwrap_or(0);
            (matched, rank, order, Reverse((half(&high), half(&low)))) as Rank
        }
    });
    let (total, found) = searcher.search(&query, &(count, top))?;
    // One key column per segment: opening it reads its header, too slow to repeat per hit.
    let columns: Vec<Option<StrColumn>> = searcher.segment_readers().iter().map(|segment| segment.fast_fields().str(KEY).ok().flatten()).collect();
    let keys: Vec<Json> = found
        .into_iter()
        .map(|(_, at)| {
            let segment = searcher.segment_reader(at.segment_ord);
            let column = columns[at.segment_ord as usize].as_ref();
            let ord = column.and_then(|column| column.ords().first(at.doc_id));
            let key = names.get(&segment.segment_id()).zip(ord).and_then(|(decoded, ord)| decoded.keys.get(ord as usize));
            Json::String(key.map(|key| key.to_string()).unwrap_or_default())
        })
        .collect();
    Ok(hits(keys, total as u64, distribution))
}
