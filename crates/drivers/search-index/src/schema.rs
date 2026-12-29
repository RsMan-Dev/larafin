//! The index's schema, and how a document is written into it: the key, the score's name, and each marked field.
use laravel::search::{Document, Field, Index, Kind};
use serde_json::Value as Json;
use tantivy::schema::{FAST, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions};
use tantivy::TantivyDocument;

use crate::text::{ANALYZER, search_key};

pub(crate) const KEY: &str = "__key";
pub(crate) const NAME: &str = "__name";
/// The key as a 128-bit number in two halves: ties break on it without reading a string per hit.
pub(crate) const KEY_HIGH: &str = "__key_high";
pub(crate) const KEY_LOW: &str = "__key_low";

/// The tantivy field of a marked text field, named apart from its filter and sort field of the same name.
pub(crate) fn text_name(name: &str) -> String {
    format!("text:{name}")
}

/// The marked field that holds the document's name for the score: the first text field, as Jellyfin's name.
fn name_field(index: &Index) -> Option<&Field> {
    index.fields.iter().find(|field| field.text.is_some())
}

/// The schema of an index: the key, the score's name, and each marked field as its text, its filter and its sort.
pub(crate) fn schema(index: &Index) -> Schema {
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

pub(crate) fn key_text(key: &Json) -> String {
    match key {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The tantivy name of an index field, and its kind: the key is an ID.
pub(crate) fn column(index: &Index, name: &str) -> laravel::Result<(String, Kind, bool, bool)> {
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

pub(crate) fn document(index: &Index, schema: &Schema, source: &Document) -> laravel::Result<TantivyDocument> {
    let mut out = TantivyDocument::default();
    out.add_text(schema.get_field(KEY)?, key_text(&source.key));
    let order = key_order(&source.key);
    out.add_u64(schema.get_field(KEY_HIGH)?, (order >> 64) as u64);
    out.add_u64(schema.get_field(KEY_LOW)?, order as u64);
    if let Some(name) = name_field(index) {
        // Stored cleaned, as Jellyfin's score reads it, so a search compares without cleaning each document again.
        let text = source.fields.get(name.name).and_then(Json::as_str).map(search_key).unwrap_or_default();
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
