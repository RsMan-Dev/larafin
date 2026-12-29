# Larafin

A media server that speaks Jellyfin's API, built on Laravel for Rust, with an Inertia, SolidJS and UnoCSS web client.

## Layout

- `src/`: the application, which only assembles: `app.rs` (providers, middleware, ticks), `http/` (the web client's pages and the middlewares), `routes/web.rs`, `listeners/`. A feature goes in a crate, not here.
- `crates/`: one crate per responsibility, in a folder per family. A crate never depends on the application, and registers what it has (settings, services, listeners, jobs, routes) through its `ServiceProvider`, added in `src/app.rs`. Code that two crates need is a service of its own.
  - `db/`: the models, their events and policies, and `migrations/`.
  - `api/`: one crate per module of Jellyfin's API: `routes.rs`, and the handlers in one file per subject. An API crate depends on services, never on another API crate.
  - `core/`: the ground the rest stands on: the settings read from the environment, the JSON answers, the OpenAPI description, and Jellyfin's own: the casing of its routes, its configuration documents, its languages and ratings.
  - `formats/`: files read without FFmpeg: XML, M3U, subtitles, Matroska's index, DVD and Blu-ray folders.
  - `library/`: the names of the files.
  - `drivers/`: what plugs into the framework's own services: the embedded search engine, the SMTP transport of its mailer.
  - `streaming/`: `abr`, the rules that follow the link; `hls`, the playlists, segments and live runs; `encoder`, the program that copies and encodes the streams, a workspace of its own linked to FFmpeg.
  - `services/`: what the routes, the jobs and the pages share, each one responsibility: accounts, items, playback, scan, live TV, metadata, jobs, extensions.
  - `servers/`: the protocols answered beside the API: DLNA and auto-discovery.
- `patches/`: copies of laravel-rust crates with fixes upstream does not have. `patches/README.md` says why each is there; port them at each upgrade.
- `extensions/`: the WebAssembly extensions and their SDK. `resources/js/`: the web client. `tests/`: feature tests.

## Commands

- Tests: `cargo test` for the application, on the database `.env` names (`.env.example`: SQLite); one with `cargo test NAME`, one crate with `cargo test -p larafin-NAME`.
- All of it, as the CI does: `cargo test --locked -p larafin -p 'larafin-*'` and `cargo clippy --all-targets --locked -p larafin -p 'larafin-*' -- -D warnings`.
- An API change: `npm run api`, and commit the client it writes.
- Web client: `npm run types:check`, `npm run check`, `npm run build`.

## Conventions

- Look the framework up in its own docs, for the version installed, before using an API: the `writing-laravel-rust-apps` skill finds them.
- Behave as Jellyfin does, and say so in a comment where larafin departs from it on purpose.
- A comment says why, never what; no number without where it comes from.
- Nothing is computed ahead or stored when it can be read when asked.

## Skills

Load the one that fits from `.agents/skills/`. They are Laravel's, for the version of `laravel-rust` in use:

- `upgrading-laravel-rust`: moving to a new release.
- `inertia-frontend`: the server's side of it (props, redirects, flash, errors) and its checks. What it says of React and Tailwind does not apply: the client is in SolidJS and UnoCSS, so follow the files beside the one you change.
- `writing-laravel-rust-apps`, `database-and-models`, `validation-and-input`, `auth-and-authorization`, `queues-and-workflows`, `testing-laravel-rust-apps`.
