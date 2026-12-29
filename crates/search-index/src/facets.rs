//! The distinct values of the fields a search counts, among the documents it matches.
use std::collections::HashMap;
use std::sync::Arc;

use laravel::search::{Index, Kind};
use serde_json::Value as Json;
use tantivy::collector::{Collector, SegmentCollector};
use tantivy::columnar::{Column, StrColumn};
use tantivy::query::Query;
use tantivy::schema::Schema;
use tantivy::{DocId, Score, Searcher, SegmentOrdinal, SegmentReader};

use crate::ranking::decode;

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
pub(crate) fn facet_distribution(index: &Index, schema: &Schema, searcher: &Searcher, query: &dyn Query, facets: &[String]) -> laravel::Result<Json> {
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
