//! The `embedded` search engine: one tantivy index per search index, in a folder, with no server. The processes of an installation
//! (the server, its worker, a command) share the folder: each writes in its turn, and reads what the others wrote.
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use laravel::container::Container;
use laravel::search::{Document, Engine, EngineDefinition, Expression, Field, Filter, Hits, Index, Kind, Operator, Ranking, Search};
use levenshtein_automata::{DFA, Distance, LevenshteinAutomatonBuilder, SINK_STATE};
use serde_json::Value as Json;
use tantivy::collector::{Collector, Count, SegmentCollector, TopDocs};
use tantivy::query::{AllQuery, BooleanQuery, ConstScoreQuery, EnableScoring, ExistsQuery, Explanation, Occur, Query, RangeQuery, Scorer, TermQuery, TermSetQuery, Weight};
use tantivy::schema::{FAST, Field as TantivyField, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions};
use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, SimpleTokenizer, TextAnalyzer};
use tantivy::columnar::{Column, StrColumn};
use tantivy::index::SegmentId;
use tantivy::{DocId, DocSet, Index as Tantivy, IndexReader, IndexWriter, ReloadPolicy, Score, Searcher, SegmentOrdinal, SegmentReader, TERMINATED, TantivyDocument, Term};
use tantivy_fst::Automaton;

use crate::config::search::EmbeddedSearch;
use crate::models::Item;

const KEY: &str = "__key";
const NAME: &str = "__name";
/// The key as a 128-bit number in two halves: ties break on it without reading a string per hit.
const KEY_HIGH: &str = "__key_high";
const KEY_LOW: &str = "__key_low";
const ANALYZER: &str = "embedded";
const WRITER_BYTES: usize = 50_000_000;
/// The framework's default window when a search has no limit.
const DEFAULT_LIMIT: u64 = 1_000;
/// Text fields matched by prefix or exact term only: their dictionaries are large, a typo there matches too much.
const EXACT_FIELDS: [&str; 2] = ["suffixes", "sort_name"];

/// A word matched without a typo outweighs any typo match, which scores at most 10 per letter of the word.
const EXACT: i32 = 1000;

tokio::task_local! {
    /// Set while an HTTP request runs: its writes stay pending until `commit_all` ends the request.
    static DEFERRED: ();
}

/// Every engine's state, held weakly: each app has its own engine, and a request's commit reaches all of them.
static STATES: Mutex<Vec<Weak<State>>> = Mutex::new(Vec::new());

/// The engine's state: the folder of the indexes, and each open index with its reader.
struct State {
    root: PathBuf,
    shards: Mutex<HashMap<String, Arc<Shard>>>,
}

struct Shard {
    dir: PathBuf,
    index: Tantivy,
    reader: IndexReader,
    /// The index's description when the reader last read it: another process's commit changes it.
    seen: Mutex<Vec<u8>>,
    /// The changes to commit, kept here until they are: only one process at a time may hold tantivy's writer.
    pending: Mutex<Vec<Change>>,
    /// Each live segment's names and keys, decoded once: a segment never changes, and a lookup in its
    /// dictionary decompresses a whole block, where an array is read in nanoseconds.
    names: Mutex<HashMap<SegmentId, Decoded>>,
}

enum Change {
    /// The document of a key, in place of the one it had.
    Put(Term, TantivyDocument),
    Delete(Term),
    Clear,
}

impl Drop for Shard {
    fn drop(&mut self) {
        if let Err(error) = commit(self) {
            tracing::error!(%error, "the embedded search could not commit its last changes");
        }
    }
}

/// A segment's names, cleaned by `Item::search_key`, and keys, by ordinal.
#[derive(Clone, Default)]
struct Decoded {
    names: Arc<Vec<Box<str>>>,
    keys: Arc<Vec<Box<str>>>,
    /// The text fields a search sorted by, decoded on that first sort: their texts only make the ranks.
    sorted: HashMap<String, Arc<Vec<Box<str>>>>,
    /// Each sorted text field's rank by ordinal, among the texts of all live segments: valid while they are the same.
    ranks: HashMap<String, Arc<Vec<u32>>>,
}

#[derive(Clone)]
pub struct Embedded(Arc<State>);

/// The factory the application registers as `embedded`, reading the folder from `SEARCH_EMBEDDED_PATH`.
pub async fn engine(_: Container, _: EngineDefinition) -> laravel::Result<Embedded> {
    let root = PathBuf::from(laravel::config().section::<EmbeddedSearch>().path.clone());
    let state = Arc::new(State { root, shards: Mutex::new(HashMap::new()) });
    let mut states = STATES.lock().map_err(|_| laravel::Error::msg("the embedded search states are poisoned"))?;
    states.retain(|state| state.strong_count() > 0);
    states.push(Arc::downgrade(&state));
    Ok(Embedded(state))
}

/// Runs `future` as an HTTP request: its search writes wait for `commit_all`, one commit at the request's end.
pub async fn deferring<F: std::future::Future>(future: F) -> F::Output {
    DEFERRED.scope((), future).await
}

/// Commits the writes that requests deferred, on a blocking thread; a failure is logged and the next search retries it.
pub async fn commit_all() {
    let states: Vec<Arc<State>> = STATES.lock().map(|states| states.iter().filter_map(Weak::upgrade).collect()).unwrap_or_default();
    let shards: Vec<Arc<Shard>> = states
        .iter()
        .filter_map(|state| state.shards.lock().ok())
        .flat_map(|shards| shards.values().filter(|shard| shard.pending.try_lock().map_or(true, |pending| !pending.is_empty())).cloned().collect::<Vec<_>>())
        .collect();
    if shards.is_empty() {
        return;
    }
    let done = tokio::task::spawn_blocking(move || {
        for shard in shards {
            if let Err(error) = commit(&shard) {
                tracing::error!(%error, "the embedded search could not commit a request's changes");
            }
        }
    })
    .await;
    if let Err(error) = done {
        tracing::error!(%error, "the embedded search commit stopped");
    }
}

fn analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(SimpleTokenizer::default()).filter(LowerCaser).filter(AsciiFoldingFilter).build()
}

/// The words of `text` as the text fields index them, so a term matches a field the way the field was written. A
/// repeated word is kept once, at its last place so that the last word stays the prefix: twice, it would count as
/// two of the words `text_query` requires ("2 fast 2 furious" found every "Episode 2").
fn words(text: &str) -> Vec<String> {
    let mut analyzer = analyzer();
    let mut stream = analyzer.token_stream(text);
    let mut words: Vec<String> = Vec::new();
    while stream.advance() {
        let word = stream.token().text.clone();
        words.retain(|w| *w != word);
        words.push(word);
    }
    words
}

/// The tantivy field of a marked text field, named apart from its filter and sort field of the same name.
fn text_name(name: &str) -> String {
    format!("text:{name}")
}

/// The marked field that holds the document's name for the score: the first text field, as Jellyfin's name.
fn name_field(index: &Index) -> Option<&Field> {
    index.fields.iter().find(|field| field.text.is_some())
}

/// The schema of an index: the key, the score's name, and each marked field as its text, its filter and its sort.
fn schema(index: &Index) -> Schema {
    let mut builder = Schema::builder();
    builder.add_text_field(KEY, STRING | STORED | FAST);
    builder.add_u64_field(KEY_HIGH, FAST);
    builder.add_u64_field(KEY_LOW, FAST);
    if name_field(index).is_some() {
        builder.add_text_field(NAME, STRING | FAST);
    }
    let text = TextOptions::default().set_indexing_options(TextFieldIndexing::default().set_tokenizer(ANALYZER).set_index_option(IndexRecordOption::WithFreqs));
    for field in index.fields {
        if field.text.is_some() {
            builder.add_text_field(&text_name(field.name), text.clone());
        }
        if field.filter || field.sort {
            match field.kind {
                Kind::Text | Kind::Id => {
                    builder.add_text_field(field.name, STRING | FAST);
                }
                Kind::Float => {
                    builder.add_f64_field(field.name, INDEXED | FAST);
                }
                Kind::Integer | Kind::Bool | Kind::Timestamp | Kind::Date => {
                    builder.add_i64_field(field.name, INDEXED | FAST);
                }
            }
        }
    }
    builder.build()
}

/// The key's order as a number: a UUID's 128 bits, an integer's value, otherwise its first 16 bytes.
// shortcut: two string keys sharing their first 16 bytes tie, which no UUID or integer key does.
fn key_order(key: &Json) -> u128 {
    if let Some(n) = key.as_i64() {
        return u128::from((n as u64) ^ (1 << 63)) << 64;
    }
    let text = key_text(key);
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() == 32
        && let Ok(n) = u128::from_str_radix(&hex, 16) {
            return n;
        }
    let mut bytes = [0; 16];
    let len = text.len().min(16);
    bytes[..len].copy_from_slice(&text.as_bytes()[..len]);
    u128::from_be_bytes(bytes)
}

fn key_text(key: &Json) -> String {
    match key {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The tantivy name of an index field, and its kind: the key is an ID.
fn column(index: &Index, name: &str) -> laravel::Result<(String, Kind, bool, bool)> {
    if name == index.key {
        return Ok((KEY.to_owned(), Kind::Id, false, false));
    }
    let field = index.field(name).ok_or_else(|| laravel::Error::msg(format!("`{name}` is not a marked field of `{}`", index.model)))?;
    Ok((name.to_owned(), field.kind, field.optional, field.array))
}

fn add_value(document: &mut TantivyDocument, schema: &Schema, name: &str, kind: Kind, value: &Json) -> laravel::Result<()> {
    let field = schema.get_field(name)?;
    match kind {
        Kind::Text | Kind::Id => {
            if let Some(text) = value.as_str() {
                document.add_text(field, text);
            }
        }
        Kind::Float => {
            if let Some(number) = value.as_f64() {
                document.add_f64(field, number);
            }
        }
        Kind::Bool => {
            if let Some(flag) = value.as_bool() {
                document.add_i64(field, i64::from(flag));
            }
        }
        Kind::Integer | Kind::Timestamp | Kind::Date => {
            if let Some(number) = value.as_i64() {
                document.add_i64(field, number);
            }
        }
    }
    Ok(())
}

fn document(index: &Index, schema: &Schema, source: &Document) -> laravel::Result<TantivyDocument> {
    let mut out = TantivyDocument::default();
    out.add_text(schema.get_field(KEY)?, key_text(&source.key));
    let order = key_order(&source.key);
    out.add_u64(schema.get_field(KEY_HIGH)?, (order >> 64) as u64);
    out.add_u64(schema.get_field(KEY_LOW)?, order as u64);
    if let Some(name) = name_field(index) {
        // Stored cleaned, as Jellyfin's score reads it, so a search compares without cleaning each document again.
        let text = source.fields.get(name.name).and_then(Json::as_str).map(Item::search_key).unwrap_or_default();
        out.add_text(schema.get_field(NAME)?, text);
    }
    for field in index.fields {
        if let Some(text) = source.fields.get(field.name).and_then(Json::as_str)
            && field.text.is_some() {
                out.add_text(schema.get_field(&text_name(field.name))?, text);
            }
        if !(field.filter || field.sort) {
            continue;
        }
        match source.fields.get(field.name) {
            None | Some(Json::Null) => {}
            Some(Json::Array(values)) => {
                for value in values {
                    add_value(&mut out, schema, field.name, field.kind, value)?;
                }
            }
            Some(value) => add_value(&mut out, schema, field.name, field.kind, value)?,
        }
    }
    Ok(out)
}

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

/// Edit distances 0, 1 and 2: each builder costs more than a DFA, so they are built once.
static BUILDERS: LazyLock<[LevenshteinAutomatonBuilder; 3]> = LazyLock::new(|| [0, 1, 2].map(|distance| LevenshteinAutomatonBuilder::new(distance, true)));

/// A word's automaton over a term dictionary. `prefix` accepts the terms starting with a string within the distance,
/// and its state keeps the best distance seen along the way. Not `FuzzyTermQuery`, which reports no distance, and whose
/// prefix DFA misses terms (tantivy#3200): so the DFA comes from `build_dfa` and the prefix is handled here.
struct Fuzzy {
    dfa: DFA,
    prefix: bool,
}

/// The DFA state, and the best distance met on a prefix (prefix mode only).
type Cursor = (u32, Option<u8>);

impl Fuzzy {
    fn new(word: &str, distance: u8, prefix: bool) -> Fuzzy {
        Fuzzy { dfa: BUILDERS[usize::from(distance)].build_dfa(word), prefix }
    }

    fn exact(&self, state: u32) -> Option<u8> {
        match self.dfa.distance(state) {
            Distance::Exact(distance) => Some(distance),
            Distance::AtLeast(_) => None,
        }
    }

    /// The distance of a term the dictionary yields: the stream does not expose the state, so the term is replayed.
    fn distance(&self, term: &[u8]) -> Option<u8> {
        let state = term.iter().fold(self.start(), |state, &byte| self.accept(&state, byte));
        if self.prefix { state.1 } else { self.exact(state.0) }
    }
}

impl Automaton for Fuzzy {
    type State = Cursor;

    fn start(&self) -> Cursor {
        let initial = self.dfa.initial_state();
        (initial, if self.prefix { self.exact(initial) } else { None })
    }

    fn is_match(&self, state: &Cursor) -> bool {
        if self.prefix { state.1.is_some() } else { self.exact(state.0).is_some() }
    }

    fn can_match(&self, state: &Cursor) -> bool {
        state.1.is_some() || state.0 != SINK_STATE
    }

    fn will_always_match(&self, state: &Cursor) -> bool {
        state.1.is_some()
    }

    fn accept(&self, state: &Cursor, byte: u8) -> Cursor {
        let next = self.dfa.transition(state.0, byte);
        let best = if self.prefix { [state.1, self.exact(next)].into_iter().flatten().min() } else { None };
        (next, best)
    }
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

/// One value of a sort key: the score, or a field of a document.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
enum Cell {
    Int(Option<i64>),
    Float(Option<f64>),
    Text(Option<u32>),
}

/// A value of a sort key, where a descending value sorts first in the collector, which takes the largest first.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    value: Cell,
    descending: bool,
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let order = self.value.partial_cmp(&other.value)?;
        Some(if self.descending { order } else { order.reverse() })
    }
}

/// The collector's sort key: the score, then each order's values, then the key, smallest first.
type Rank = (u32, u8, Vec<Key>, Reverse<(u64, u64)>);

/// A field to order by, read from each segment's fast fields.
#[derive(Clone)]
struct Sorted {
    name: String,
    kind: Kind,
    descending: bool,
}

enum Reader {
    Int(Column<i64>),
    Float(Column<f64>),
    Text(StrColumn, Arc<Vec<u32>>),
}

/// The names of a segment by ordinal, read in one pass: a lookup per hit would decode a dictionary block each time.
fn decode(segment: &SegmentReader, field: &str) -> Arc<Vec<Box<str>>> {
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
fn segment_names(shard: &Shard, searcher: &Searcher, sorted: &[Sorted]) -> laravel::Result<HashMap<SegmentId, Decoded>> {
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

/// Jellyfin's `score` for a name the index holds already cleaned by `Item::search_key`, without its allocations.
fn name_rank(name: &str, key: &str) -> u8 {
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

fn open(segment: &SegmentReader, sorted: &Sorted, decoded: Option<&Decoded>) -> Option<Reader> {
    let fields = segment.fast_fields();
    Some(match sorted.kind {
        Kind::Text | Kind::Id => Reader::Text(fields.str(&sorted.name).ok()??, decoded?.ranks.get(&sorted.name)?.clone()),
        Kind::Float => Reader::Float(fields.f64(&sorted.name).ok()?),
        Kind::Integer | Kind::Bool | Kind::Timestamp | Kind::Date => Reader::Int(fields.i64(&sorted.name).ok()?),
    })
}

/// The keys and the total of a search, with the same keys and total as the response, which `Item::search(..).raw()` returns.
fn hits(keys: Vec<Json>, total: u64, distribution: Option<Json>) -> Hits {
    let mut raw = serde_json::json!({ "keys": keys, "total": total });
    if let Some(distribution) = distribution {
        raw["facetDistribution"] = distribution;
    }
    Hits::new(keys, total).raw(raw)
}

/// Counts, per field, the matching documents that hold each value: a text value by its term ordinal, a number by its bits.
struct FacetCollector(Vec<(String, Kind)>);

/// A field's column, and its counts in one segment; `None` when the segment has no column for it.
type Facet = Option<(FacetValues, HashMap<u64, u64>)>;

enum FacetValues {
    Text(StrColumn, Arc<Vec<Box<str>>>),
    Number(Column<i64>),
}

struct FacetSegment {
    facets: Vec<Facet>,
    seen: Vec<u64>,
}

impl Collector for FacetCollector {
    type Fruit = Vec<HashMap<String, u64>>;
    type Child = FacetSegment;

    fn for_segment(&self, _: SegmentOrdinal, segment: &SegmentReader) -> tantivy::Result<FacetSegment> {
        let fields = segment.fast_fields();
        let facets = self.0.iter().map(|(name, kind)| match kind {
            Kind::Text | Kind::Id => fields.str(name).ok().flatten().map(|column| (FacetValues::Text(column, decode(segment, name)), HashMap::new())),
            _ => fields.i64(name).ok().map(|column| (FacetValues::Number(column), HashMap::new())),
        }).collect();
        Ok(FacetSegment { facets, seen: Vec::new() })
    }

    fn requires_scoring(&self) -> bool {
        false
    }

    fn merge_fruits(&self, fruits: Vec<Self::Fruit>) -> tantivy::Result<Self::Fruit> {
        Ok(fruits.into_iter().reduce(|mut total, fruit| {
            for (sum, counts) in total.iter_mut().zip(fruit) {
                for (value, n) in counts {
                    *sum.entry(value).or_default() += n;
                }
            }
            total
        }).unwrap_or_else(|| vec![HashMap::new(); self.0.len()]))
    }
}

impl SegmentCollector for FacetSegment {
    type Fruit = Vec<HashMap<String, u64>>;

    fn collect(&mut self, doc: DocId, _: Score) {
        for (values, counts) in self.facets.iter_mut().flatten() {
            self.seen.clear();
            match values {
                FacetValues::Text(column, _) => self.seen.extend(column.ords().values_for_doc(doc)),
                FacetValues::Number(column) => self.seen.extend(column.values_for_doc(doc).map(|n| n as u64)),
            }
            // A document counts once per value, however many times a list repeats it.
            self.seen.sort_unstable();
            self.seen.dedup();
            for key in &self.seen {
                *counts.entry(*key).or_default() += 1;
            }
        }
    }

    fn harvest(self) -> Self::Fruit {
        self.facets.into_iter().map(|facet| facet.map_or_else(HashMap::new, |(values, counts)| counts.into_iter().map(|(key, n)| {
            let value = match &values {
                FacetValues::Text(_, names) => names.get(key as usize).map_or_else(String::new, |name| name.to_string()),
                FacetValues::Number(_) => (key as i64).to_string(),
            };
            (value, n)
        }).collect())).collect()
    }
}

/// The distinct values of `facets` among the documents `query` matches, with how many documents hold each one.
fn facet_distribution(index: &Index, schema: &Schema, searcher: &Searcher, query: &dyn Query, facets: &[String]) -> laravel::Result<Json> {
    let mut marks = Vec::new();
    for name in facets {
        let field = index.field(name).filter(|field| field.filter || field.sort).ok_or_else(|| laravel::Error::msg(format!("`{name}` is not a filterable field of `{}`", index.model)))?;
        if !matches!(field.kind, Kind::Text | Kind::Id | Kind::Integer | Kind::Timestamp | Kind::Date) {
            return Err(laravel::Error::msg(format!("facets count text and integer fields, not `{name}`")));
        }
        schema.get_field(name).map_err(|_| laravel::Error::msg(format!("the index has no column for `{name}`: rebuild it with search:index and search:import")))?;
        marks.push((name.clone(), field.kind));
    }
    let counted = searcher.search(query, &FacetCollector(marks))?;
    let distribution = facets.iter().zip(counted).map(|(name, values)| {
        (name.clone(), Json::Object(values.into_iter().map(|(value, n)| (value, Json::from(n))).collect()))
    });
    Ok(Json::Object(distribution.collect()))
}

fn cell(reader: Option<&Reader>, doc: DocId) -> Cell {
    match reader {
        Some(Reader::Int(column)) => Cell::Int(column.first(doc)),
        Some(Reader::Float(column)) => Cell::Float(column.first(doc)),
        Some(Reader::Text(column, ranks)) => Cell::Text(column.ords().first(doc).and_then(|ord| ranks.get(ord as usize)).copied()),
        None => Cell::Int(None),
    }
}

impl Embedded {
    fn shard(&self, index: &Index, create: bool) -> laravel::Result<Option<Arc<Shard>>> {
        let mut shards = self.0.shards.lock().map_err(|_| laravel::Error::msg("the embedded search lock is poisoned"))?;
        let dir = self.0.root.join(&index.name);
        let mut described = description(&dir)?;
        if let Some(shard) = shards.get(&index.name) {
            if described.as_ref().is_some_and(|now| shard.shows(now).unwrap_or(false)) {
                return Ok(Some(shard.clone()));
            }
            // Deleted or built again by another process, maybe with other fields.
            shards.remove(&index.name);
        }
        if described.is_none() {
            if !create {
                return Ok(None);
            }
            let _turn = turn(&dir)?;
            described = description(&dir)?;
            if described.is_none() {
                std::fs::create_dir_all(&dir)?;
                Tantivy::create_in_dir(&dir, schema(index))?;
                described = description(&dir)?;
            }
        }
        let built = Tantivy::open_in_dir(&dir)?;
        built.tokenizers().register(ANALYZER, analyzer());
        let reader = built.reader_builder().reload_policy(ReloadPolicy::Manual).try_into()?;
        let shard = Arc::new(Shard { dir, index: built, reader, seen: Mutex::new(described.unwrap_or_default()), pending: Mutex::default(), names: Mutex::default() });
        shards.insert(index.name.clone(), shard.clone());
        Ok(Some(shard))
    }

    /// Run `work` on a blocking thread, with the shard of `index` when it exists or `create` makes it.
    async fn run<T: Send + 'static>(&self, index: &Index, create: bool, work: impl FnOnce(Option<Arc<Shard>>, &Index) -> laravel::Result<T> + Send + 'static) -> laravel::Result<T> {
        let (engine, index) = (self.clone(), index.clone());
        tokio::task::spawn_blocking(move || {
            let shard = engine.shard(&index, create)?;
            work(shard, &index)
        })
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?
    }
}

/// What tantivy tells of the index in `dir`, replaced whole at each commit; None when there is no index.
fn description(dir: &Path) -> laravel::Result<Option<Vec<u8>>> {
    match std::fs::read(dir.join("meta.json")) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Waits for the turn of this process to write the index in `dir`, which lasts until the file is dropped.
fn turn(dir: &Path) -> laravel::Result<std::fs::File> {
    if let Some(root) = dir.parent() {
        std::fs::create_dir_all(root)?;
    }
    let file = std::fs::File::options().create(true).append(true).open(dir.with_extension("lock"))?;
    file.lock()?;
    Ok(file)
}

impl Shard {
    /// Has the reader show the index described by `now`; false when it is another index, with other fields.
    fn shows(&self, now: &[u8]) -> laravel::Result<bool> {
        let mut seen = self.seen.lock().map_err(|_| laravel::Error::msg("the embedded search reader is poisoned"))?;
        if *seen != now {
            if self.index.load_metas()?.schema != self.index.schema() {
                return Ok(false);
            }
            self.reader.reload()?;
            *seen = now.to_vec();
        }
        Ok(true)
    }
}

/// Adds `changes` to the pending ones, and commits them now unless `defer` leaves them to `commit_all`.
fn write(shard: &Shard, defer: bool, changes: impl IntoIterator<Item = Change>) -> laravel::Result<()> {
    shard.pending.lock().map_err(|_| laravel::Error::msg("the embedded search changes are poisoned"))?.extend(changes);
    if defer { Ok(()) } else { commit(shard) }
}

/// Commits the pending changes and shows them to the searches before returning: the framework calls the engine once the
/// database transaction commits, so the index follows it at once. They stay pending when it fails, for the next commit.
fn commit(shard: &Shard) -> laravel::Result<()> {
    let mut pending = shard.pending.lock().map_err(|_| laravel::Error::msg("the embedded search changes are poisoned"))?;
    if pending.is_empty() {
        return Ok(());
    }
    let _turn = turn(&shard.dir)?;
    let mut writer: IndexWriter = shard.index.writer_with_num_threads(1, WRITER_BYTES)?;
    for change in pending.iter() {
        match change {
            Change::Put(key, document) => {
                writer.delete_term(key.clone());
                writer.add_document(document.clone())?;
            }
            Change::Delete(key) => {
                writer.delete_term(key.clone());
            }
            Change::Clear => {
                writer.delete_all_documents()?;
            }
        }
    }
    writer.commit()?;
    shard.reader.reload()?;
    pending.clear();
    drop(pending);
    // The segments this commit merges: a writer dropped before the end leaves them all apart.
    writer.wait_merging_threads()?;
    Ok(())
}

impl Engine for Embedded {
    fn supports_expressions(&self) -> bool {
        true
    }

    async fn upsert(&self, index: &Index, documents: &[Document]) -> laravel::Result<()> {
        let documents = documents.to_vec();
        // Read here: the blocking thread that runs the write has no task-local of the request.
        let defer = DEFERRED.try_with(|_| ()).is_ok();
        self.run(index, true, move |shard, index| {
            let shard = shard.ok_or_else(|| laravel::Error::msg("the index was not created"))?;
            let schema = shard.index.schema();
            let key = schema.get_field(KEY)?;
            let rows = documents.iter().map(|source| document(index, &schema, source)).collect::<laravel::Result<Vec<_>>>()?;
            write(&shard, defer, documents.iter().zip(rows).map(|(source, row)| Change::Put(Term::from_field_text(key, &key_text(&source.key)), row)))
        })
        .await
    }

    async fn delete(&self, index: &Index, keys: &[Json]) -> laravel::Result<()> {
        let keys: Vec<String> = keys.iter().map(key_text).collect();
        let defer = DEFERRED.try_with(|_| ()).is_ok();
        self.run(index, false, move |shard, _| {
            let Some(shard) = shard else { return Ok(()) };
            let key = shard.index.schema().get_field(KEY)?;
            write(&shard, defer, keys.iter().map(|text| Change::Delete(Term::from_field_text(key, text))))
        })
        .await
    }

    async fn search(&self, index: &Index, search: &Search) -> laravel::Result<Hits> {
        if !matches!(search.ranking, Ranking::Text) {
            return Err(laravel::Error::msg("the embedded engine searches text only: a semantic or hybrid search needs a meilisearch or typesense engine"));
        }
        let search = search.clone();
        self.run(index, false, move |shard, index| {
            let Some(shard) = shard else { return Ok(hits(Vec::new(), 0, None)) };
            commit(&shard)?;
            let schema = shard.index.schema();
            let searcher = shard.reader.searcher();
            let query = query(index, &schema, &searcher, &search)?;
            let key = Item::search_key(&search.terms);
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
        })
        .await
    }

    async fn flush(&self, index: &Index) -> laravel::Result<()> {
        self.run(index, false, move |shard, _| {
            let Some(shard) = shard else { return Ok(()) };
            write(&shard, false, [Change::Clear])
        })
        .await
    }

    async fn sync_index(&self, index: &Index) -> laravel::Result<()> {
        self.run(index, true, |_, _| Ok(())).await
    }

    async fn delete_index(&self, name: &str) -> laravel::Result<bool> {
        let mut shards = self.0.shards.lock().map_err(|_| laravel::Error::msg("the embedded search lock is poisoned"))?;
        shards.remove(name);
        let dir = self.0.root.join(name);
        let _turn = turn(&dir)?;
        let existed = dir.exists();
        if existed {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Restricted Damerau distance (optimal string alignment), the oracle of the automaton's costs.
    fn osa(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        d[0].iter_mut().enumerate().for_each(|(j, cell)| *cell = j);
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
                }
            }
        }
        d[a.len()][b.len()]
    }

    /// The best distance from the word to a prefix of the term, the empty prefix included, up to 2.
    fn best_prefix(word: &str, term: &str) -> Option<u8> {
        let chars: Vec<char> = term.chars().collect();
        let best = (0..=chars.len()).map(|n| osa(word, &chars[..n].iter().collect::<String>())).min()?;
        (best <= 2).then_some(best as u8)
    }

    #[test]
    fn a_repeated_word_counts_once_and_the_last_word_stays_last() {
        assert_eq!(words("2 Fast 2 Furious"), ["fast", "2", "furious"]);
        assert_eq!(words("fast 2 fast"), ["2", "fast"]);
    }

    #[test]
    fn prefix_at_distance_two_finds_what_the_prefix_dfa_misses() {
        assert_eq!(Fuzzy::new("bacd", 2, true).distance(b"bdaa"), Some(2));
    }

    #[test]
    fn whole_term_distances() {
        let matrix = Fuzzy::new("matrix", 1, false);
        assert_eq!(matrix.distance(b"matrix"), Some(0));
        assert_eq!(matrix.distance(b"matrjx"), Some(1));
        assert_eq!(matrix.distance(b"matrimony"), None);
    }

    #[test]
    fn prefix_distance_of_a_partial_word() {
        assert_eq!(Fuzzy::new("matri", 1, true).distance(b"matrimony"), Some(0));
    }

    #[test]
    fn prefix_distance_matches_the_oracle() {
        let pairs = [
            ("bacd", "bdaa"), ("matrix", "matrix"), ("matrix", "matrjx"), ("matrix", "matrimony"), ("matri", "matrimony"),
            ("matrix", "matrxi"), ("fellowship", "fellowsip"), ("the", "thee"), ("hobbit", "hobbt"), ("alpha", "alfa"),
            ("kitten", "sitting"), ("abc", "xbcy"), ("ab", "ba"), ("saturday", "sunday"), ("matri", "mtri"),
            ("bacd", "cabd"), ("lord", "lodr"), ("rings", "ring"), ("dune", "dnue"), ("azerty", "azerts"), ("ring", "rinng"),
        ];
        for (word, term) in pairs {
            assert_eq!(Fuzzy::new(word, 2, true).distance(term.as_bytes()), best_prefix(word, term), "{word} / {term}");
        }
    }
}
