# Patches to laravel-rust

Copies of laravel-rust crates as published on crates.io (0.7.0), with fixes that upstream does not ship yet.
Cargo builds larafin against them through `[patch.crates-io]` in Cargo.toml.
To drop a patch: delete its folder and its line in `[patch.crates-io]`, then `cargo update -p <crate>`.

| Crate | Fix |
|---|---|
| laravel-rust | tokio checks I/O every `SERVER_EVENT_INTERVAL` tasks (default 4, tokio's own is 61) |
| laravel-rust-core | `PostgresOptions` gains `pipeline_lanes` and `pipeline_per_task` (URL parameters of the same names), read by laravel-rust-database |
| laravel-rust-database | reads that one task runs at once share one connection (SQLite, MySQL, PostgreSQL without `pipeline_lanes`), queued on it, so a request never holds several connections under load |
| laravel-rust-database | PostgreSQL reads outside transactions share `pipeline_lanes` connections (32 by default, off at 0); `pipeline_per_task` (on by default) keeps one task's reads on one lane; a test's connection, which has a transaction of its own, never uses them |
| laravel-rust-database | parents with one key share the one related model of a `belongs_to`/`has_one` field, held in an `Arc` (upstream PR laravel/rust-framework#929); `DerefMut` copies a shared model first, so it needs `T: Clone` |
| laravel-rust-database | PostgreSQL rows read a column by name with one comparison when the result's column names are distinct and read in column order (cursor per row); otherwise the same scan as before |
| laravel-rust-database | a model's own select columns are one list built once per model and read in place (`Select::model_columns`), not copied into each query; each column's quoted text is kept once per quote character |
| laravel-rust-database | PostgreSQL statement cache's on/off flag is read without its lock, and a pool checkout reads the pools once unless it retries on closed ones |
| laravel-rust-search | `Model::search(..).filter(..)` takes `\|`, `&` and `!` over filterable fields (negation normal form, nulls left out of `ne`/`not_in`), and filters on `Vec` fields (`eq`/`is_in` match one element); Meilisearch and Typesense translate them, Turbopuffer by its JSON filters; other engines refuse them |
| laravel-rust-search | Typesense text searches are a `multi_search` POST with a JSON body, not a GET, because Typesense refuses a query string over 4000 characters (a filter of about a hundred UUIDs overflowed it) |
| laravel-rust-model-macros | `#[search]` fields carry their array flag and their sortability is checked at compile time (`Field::array`, `__sortable`) |
| laravel-rust-model-macros | a relation field that serde skips (`#[serde(skip)]`, `skip_serializing`) gets no serializer or deserializer function, so its related model need not implement `Serialize`: larafin's models are written through their resources (`src/jellyfin/item_attributes.rs`) |
| laravel-rust-search | Meilisearch index settings raise `faceting.maxValuesPerFacet` to 100000, so a `facets` search returns every value of a filterable field, not the first 100 |
