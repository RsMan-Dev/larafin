# Patches to laravel-rust

Copies of laravel-rust crates as published on crates.io (0.3.0), with fixes that upstream does not ship yet.
Cargo builds larafin against them through `[patch.crates-io]` in Cargo.toml.
To drop a patch: delete its folder and its line in `[patch.crates-io]`, then `cargo update -p <crate>`.

| Crate | Fix |
|---|---|
| laravel-rust | tokio checks I/O every `SERVER_EVENT_INTERVAL` tasks (default 4, tokio's own is 61) |
| laravel-rust-database | eager relations and counts of one `with`/`load`/`load_missing` read their rows together, then attach in order; only when `DB_PIPELINE_LANES` is set, one after another otherwise |
| laravel-rust-database | PostgreSQL reads outside transactions share `DB_PIPELINE_LANES` connections (off when unset); `DB_PIPELINE_PER_TASK=1` keeps one task's reads on one lane |
