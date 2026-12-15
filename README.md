<div align="center">

# Larafin

**A Jellyfin-compatible media server written in Rust, on the Laravel for Rust framework.**

[![License: GPL-2.0](https://img.shields.io/badge/license-GPL--2.0-blue.svg)](LICENSE)

</div>

> [!WARNING]
> **Larafin is in beta.** The project is young. The API, the database schema and the configuration can still change between versions. **Back up your data before you use it**, and back up your Jellyfin installation before you migrate from it. Importing from Jellyfin only reads the original Jellyfin database and never writes to it (see [Importing a Jellyfin installation](#importing-a-jellyfin-installation)), but a backup costs little.

Larafin speaks the same HTTP API as [Jellyfin](https://github.com/jellyfin/jellyfin) 12.4 (the latest version), so the apps you already use connect to it without modification: the web client, Android, Android TV, Findroid, Swiftfin, Kodi and webOS. It is built on [Laravel for Rust](https://github.com/laravel/rust-framework) (crate [`laravel-rust`](https://crates.io/crates/laravel-rust) 0.3.0), with a SolidJS + Inertia web interface.

Larafin is an independent project. It is not affiliated with or endorsed by the Jellyfin project. It exists because of the work of the Jellyfin team and contributors: the API it speaks, the clients that connect to it, and the server it learns from. Thank you.

- **Want to try it?** See [Running with Docker Compose](#running-with-docker-compose).
- **Coming from Jellyfin?** See [Importing a Jellyfin installation](#importing-a-jellyfin-installation) and the [way back](#going-back-to-jellyfin).
- **How fast is it?** See [Results](#results).
- **What works?** See [Feature status](#feature-status).
- **Want to build it?** See [Building from source](#building-from-source).
- **Want to contribute?** See [Contributing](#contributing).

## Why Larafin

Jellyfin is a great media server, and its apps are the reason to stay compatible with it. Larafin asks what the server side looks like when it is written for speed and small machines from the start.

One rule guides every change: **nothing may be slow, everything must stay compatible, and the code must stay simple, standard and built on solid rules.** A slow route is a bug. A change that breaks an app is a bug. A shortcut that leaves the framework's conventions is a bug too.

- **Strict compatibility with Jellyfin 12.4.** Routes, query keys, JSON shapes and authentication follow the Jellyfin API, so existing apps work unchanged. Everything Jellyfin-specific lives in one module (`src/jellyfin/`); the rest of the code has its own domain model.
- **Fast and frugal.** Rust, one database request per need, and responses serialized straight from the models, with no intermediate DTO layer.
- **Idiomatic framework code.** Larafin follows the conventions of `laravel-rust` first (handlers, models, migrations, console commands, queues, tests) and adds no home-made layer where the framework already has an answer.
- **Simple, safe code.** Built on `laravel-rust`; every query goes through its ORM and query builder, with no hand-written SQL in the application (migrations use SQL only for partial indexes and data backfills). No `unsafe` code, no source file over 1,000 lines, and libraries rather than home-made code. The whole project is about 75,000 lines, web interface and tests included (see [Code size](#code-size)).
- **A light web interface.** SolidJS with UnoCSS and a flat DOM, made for TVs and modest devices. It is served under `/web`, like Jellyfin's.
- **Isolated extensions, reloaded live.** Extensions are WebAssembly components with declared permissions. They extend the web interface and the server, and reload when their folder changes, without a restart. See [Extensions](#extensions).
- **SQLite or PostgreSQL.** The same code and migrations run on both.
- **A way in and a way out.** `jellyfin:import` adopts an existing Jellyfin installation. `jellyfin:export` rebuilds a Jellyfin installation from Larafin's data, so trying Larafin is not a one-way trip.

Not every Jellyfin feature exists yet. If an app calls something Larafin does not do, please open an issue.

## About this project

Larafin is in beta. Its aim is to serve the Jellyfin 12.4 API, so the apps you already use keep working, and to do it fast on small machines. It is written in Rust on [laravel-rust](https://github.com/laravel/rust-framework). The [Feature status](#feature-status) table says what works today and what does not yet.

## Running with Docker Compose

Larafin runs with a queue worker (scans, refreshes and scheduled tasks are queued jobs), on SQLite or PostgreSQL, and searches either through its database, through [Meilisearch](https://www.meilisearch.com/) or through [Typesense](https://typesense.org) (see [Choosing the search engine](#choosing-the-search-engine)). The `compose.yaml` of this repository is PostgreSQL with database search. The four combinations are below: copy the one you want into `compose.yaml`.

1. Clone the repository:

   ```sh
   git clone https://github.com/RsMan-Dev/larafin.git
   cd larafin
   ```

2. Create a `.env` file beside `compose.yaml`:

   ```sh
   APP_KEY=base64:<output of: openssl rand -base64 32>
   DB_PASSWORD=<a password of your choice>
   MEDIA_DIR=/path/to/your/media
   MEILI_MASTER_KEY=<output of: openssl rand -hex 16>
   ```

   `APP_KEY` is `base64:` followed by 32 random bytes in base64, which `openssl rand -base64 32` prints. `DB_PASSWORD` is only read with PostgreSQL, `MEILI_MASTER_KEY` only with Meilisearch. `MEDIA_DIR` is the folder that holds your media; it is mounted at `/media`. Optional: `PORT` (default `8096`) and `APP_URL` (default `http://localhost:8096`).

3. Start it:

   ```sh
   docker compose up -d
   ```

   The first start builds the image from the repository, which takes a while: the server is compiled with full LTO and the extensions to WebAssembly.

4. Open <http://localhost:8096> and create the first account in the setup wizard. Libraries are folders under `/media`.

<details>
<summary>SQLite, database search</summary>

No extra service: the database is a file in the `storage` volume.

```yaml
# Builds larafin from this repository and runs it on SQLite.
# Needs a .env beside it with APP_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    build: .
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: sqlite
      DATABASE_URL: sqlite://storage/app/database.sqlite?mode=rwc
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    volumes:
      - storage:/app/storage
      - ${MEDIA_DIR:-./media}:/media
    restart: unless-stopped

  # Scans, refreshes and scheduled tasks are queued jobs: the server only dispatches them.
  worker:
    <<: *larafin
    depends_on:
      larafin:
        condition: service_started
    entrypoint: ["larafin"]
    command: ["queue:work"]
    ports: []

volumes:
  storage:
```

</details>

<details open>
<summary>PostgreSQL, database search (this repository's <code>compose.yaml</code>)</summary>

Larafin reaches PostgreSQL through its Unix socket, shared by a volume, which serves more requests per second than TCP. The migrations turn off `synchronous_commit` for the database: commits do not wait for the disk, so a power cut can lose the last instant of writes (under a second) but never corrupts the database.

```yaml
# Builds larafin from this repository and runs it on PostgreSQL.
# Needs a .env beside it with APP_KEY and DB_PASSWORD; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    build: .
    depends_on:
      db:
        condition: service_healthy
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: postgres
      # Through PostgreSQL's Unix socket, shared by the `pgsocket` volume: no TCP stack per query.
      DATABASE_URL: postgres://larafin:${DB_PASSWORD:?set DB_PASSWORD in .env}@localhost/larafin?host=/var/run/postgresql
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    volumes:
      - storage:/app/storage
      - ${MEDIA_DIR:-./media}:/media
      - pgsocket:/var/run/postgresql
    restart: unless-stopped

  # Scans, refreshes and scheduled tasks are queued jobs: the server only dispatches them.
  worker:
    <<: *larafin
    depends_on:
      larafin:
        condition: service_started
    entrypoint: ["larafin"]
    command: ["queue:work"]
    ports: []

  db:
    image: postgres:18
    # Lighter than PostgreSQL's defaults at the same throughput: the OS page cache holds the data, and nothing replicates this database.
    # wal_level=minimal rules out streaming replication and point-in-time recovery: back up with pg_dump.
    command: ["postgres", "-c", "shared_buffers=32MB", "-c", "wal_level=minimal", "-c", "max_wal_senders=0"]
    environment:
      POSTGRES_USER: larafin
      POSTGRES_PASSWORD: ${DB_PASSWORD:?set DB_PASSWORD in .env}
      POSTGRES_DB: larafin
    volumes:
      - db:/var/lib/postgresql
      - pgsocket:/var/run/postgresql
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "larafin", "-d", "larafin"]
      interval: 2s
      retries: 30
    restart: unless-stopped

volumes:
  storage:
  db:
  pgsocket:
```

</details>

<details>
<summary>SQLite, Meilisearch</summary>

Search moves out of the database into Meilisearch, which adds a service and its index.

The server creates the indexes at start, and every change to an item, person or genre updates them. After a Jellyfin import, or when turning Meilisearch on for an existing library, fill them once:

```sh
docker compose run --rm larafin search:import Item
docker compose run --rm larafin search:import Person
docker compose run --rm larafin search:import Genre
```

A search through Meilisearch keeps at most the 1000 best-matching items.

```yaml
# Builds larafin from this repository and runs it on SQLite, searching through Meilisearch.
# Needs a .env beside it with APP_KEY and MEILI_MASTER_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    build: .
    depends_on:
      meilisearch:
        condition: service_healthy
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: sqlite
      DATABASE_URL: sqlite://storage/app/database.sqlite?mode=rwc
      SEARCH_ENGINE: meilisearch
      MEILISEARCH_HOST: http://meilisearch:7700
      MEILISEARCH_KEY: ${MEILI_MASTER_KEY:?set MEILI_MASTER_KEY in .env}
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates and creates the search indexes, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && larafin search:index && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    volumes:
      - storage:/app/storage
      - ${MEDIA_DIR:-./media}:/media
    restart: unless-stopped

  # Scans, refreshes and scheduled tasks are queued jobs: the server only dispatches them.
  worker:
    <<: *larafin
    depends_on:
      larafin:
        condition: service_started
    entrypoint: ["larafin"]
    command: ["queue:work"]
    ports: []

  meilisearch:
    image: getmeili/meilisearch:v1.60
    environment:
      MEILI_ENV: production
      MEILI_MASTER_KEY: ${MEILI_MASTER_KEY:?set MEILI_MASTER_KEY in .env}
      MEILI_NO_ANALYTICS: "true"
    volumes:
      - meili:/meili_data
    healthcheck:
      test: ["CMD", "curl", "-fs", "http://localhost:7700/health"]
      interval: 2s
      retries: 30
    restart: unless-stopped

volumes:
  storage:
  meili:
```

</details>

<details>
<summary>PostgreSQL, Meilisearch</summary>

Larafin reaches PostgreSQL through its Unix socket, shared by a volume, which serves more requests per second than TCP. The migrations turn off `synchronous_commit` for the database: commits do not wait for the disk, so a power cut can lose the last instant of writes (under a second) but never corrupts the database.

The server creates the indexes at start, and every change to an item, person or genre updates them. After a Jellyfin import, or when turning Meilisearch on for an existing library, fill them once:

```sh
docker compose run --rm larafin search:import Item
docker compose run --rm larafin search:import Person
docker compose run --rm larafin search:import Genre
```

A search through Meilisearch keeps at most the 1000 best-matching items.

```yaml
# Builds larafin from this repository and runs it on PostgreSQL, searching through Meilisearch.
# Needs a .env beside it with APP_KEY, DB_PASSWORD and MEILI_MASTER_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    build: .
    depends_on:
      db:
        condition: service_healthy
      meilisearch:
        condition: service_healthy
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: postgres
      # Through PostgreSQL's Unix socket, shared by the `pgsocket` volume: no TCP stack per query.
      DATABASE_URL: postgres://larafin:${DB_PASSWORD:?set DB_PASSWORD in .env}@localhost/larafin?host=/var/run/postgresql
      SEARCH_ENGINE: meilisearch
      MEILISEARCH_HOST: http://meilisearch:7700
      MEILISEARCH_KEY: ${MEILI_MASTER_KEY:?set MEILI_MASTER_KEY in .env}
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates and creates the search indexes, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && larafin search:index && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    volumes:
      - storage:/app/storage
      - ${MEDIA_DIR:-./media}:/media
      - pgsocket:/var/run/postgresql
    restart: unless-stopped

  # Scans, refreshes and scheduled tasks are queued jobs: the server only dispatches them.
  worker:
    <<: *larafin
    depends_on:
      larafin:
        condition: service_started
    entrypoint: ["larafin"]
    command: ["queue:work"]
    ports: []

  db:
    image: postgres:18
    # Lighter than PostgreSQL's defaults at the same throughput: the OS page cache holds the data, and nothing replicates this database.
    # wal_level=minimal rules out streaming replication and point-in-time recovery: back up with pg_dump.
    command: ["postgres", "-c", "shared_buffers=32MB", "-c", "wal_level=minimal", "-c", "max_wal_senders=0"]
    environment:
      POSTGRES_USER: larafin
      POSTGRES_PASSWORD: ${DB_PASSWORD:?set DB_PASSWORD in .env}
      POSTGRES_DB: larafin
    volumes:
      - db:/var/lib/postgresql
      - pgsocket:/var/run/postgresql
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "larafin", "-d", "larafin"]
      interval: 2s
      retries: 30
    restart: unless-stopped

  meilisearch:
    image: getmeili/meilisearch:v1.60
    environment:
      MEILI_ENV: production
      MEILI_MASTER_KEY: ${MEILI_MASTER_KEY:?set MEILI_MASTER_KEY in .env}
      MEILI_NO_ANALYTICS: "true"
    volumes:
      - meili:/meili_data
    healthcheck:
      test: ["CMD", "curl", "-fs", "http://localhost:7700/health"]
      interval: 2s
      retries: 30
    restart: unless-stopped

volumes:
  storage:
  db:
  pgsocket:
  meili:
```

</details>

### Using the prebuilt image

Each release publishes a multi-architecture image on `ghcr.io/rsman-dev/larafin`. To use it instead of building, replace `build: .` in the `larafin` service. The worker inherits it.

```yaml
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:0.1.0
    # ...the rest is unchanged
```

Then run `docker compose pull && docker compose up -d`.

### Choosing the database

Without Docker, Larafin defaults to SQLite (`DB_CONNECTION=sqlite` in `.env.example`). The [numbers below](#results) show both engines.

PostgreSQL trades memory for speed on the heavier routes (searches, sorted listings, Similar): its planner and indexes do those faster, while SQLite stays as fast on the many small reads. Larafin pipelines its reads over 32 shared PostgreSQL connections by default. The compose file's defaults keep both processes lean at full speed; each setting can be changed:

| Setting | Default in `compose.yaml` | Effect, measured on the bench |
|---|---|---|
| `cinema-mode` (Cinema mode) | Trailers of unwatched movies and a pre-roll before a movie, for users who turn cinema mode on |
| `continue-watching` (Remove from Continue Watching) | A menu command that takes a started title out of Continue Watching without marking it played |
| `pause-screen` (Pause screen) | After a few seconds of pause, the title's logo, end time, rating and overview over the dimmed picture |
| `pipeline_lanes` in `DATABASE_URL` | 32 | PostgreSQL uses about 275 MiB under load (PSS). With `&pipeline_lanes=8`: about 115 MiB, the same speed on single-item routes, 10 to 30 % less throughput on listings, searches and Similar. |
| `shared_buffers`, `wal_level=minimal`, `max_wal_senders=0` (`db` command) | 32MB, minimal, 0 | 7 to 20 MiB less than PostgreSQL's defaults at the same throughput. `minimal` rules out replication and point-in-time recovery: back up with `pg_dump`. |
| JIT | on (PostgreSQL's default) | Only compiles queries above `jit_above_cost`; the usual reads stay below it. |
| `MALLOC_CONF` | `narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0` | Larafin's peak memory about 40 % below jemalloc's defaults, at the same throughput. `dirty_decay_ms:0` lowers it further for about a fifth less throughput. |

On a small machine, lower `pipeline_lanes`, or stay on SQLite.

### Choosing the search engine

`SEARCH_ENGINE` chooses what answers searches and browsing. Each engine reads its own variables, and the default is `database`.

| `SEARCH_ENGINE` | What answers | Variables | Notes |
|---|---|---|---|
| `embedded` | Larafin's own index, built into the binary on [tantivy](https://github.com/quickwit-oss/tantivy): every request (search, filters, sorts, pagination with an exact total), in Jellyfin's relevance order. | `SEARCH_EMBEDDED_PATH` (index folder, default `storage/search`) | Embedded: no service to run. |
| `database` (default) | The database Larafin already queries, for every request. | None. | No separate index, less memory. |
| `meilisearch` | Searches with a term go to Meilisearch. Browsing (libraries, filters, sorts without a term) stays in the database. | `MEILISEARCH_HOST` (default `http://localhost:7700`), `MEILISEARCH_KEY` (optional). | Meilisearch caps the total of its hits at `maxTotalHits`, and browsing needs the exact total. |
| `typesense` | Searches and browsing, through a Typesense server. | `TYPESENSE_HOST` (default `localhost`), `TYPESENSE_PORT` (default `8108`), `TYPESENSE_PROTOCOL` (default `http`), `TYPESENSE_API_KEY` (optional). | |

Meilisearch and Typesense keep an index of the items, people and genres, updated with every change. The Meilisearch compose blocks above set its variables; the same variables apply outside Docker.

After you change `SEARCH_ENGINE`, and on an existing installation, build the index and fill it once:

```sh
docker compose run --rm larafin search:index Item
docker compose run --rm larafin search:import Item
docker compose run --rm larafin search:import Person
docker compose run --rm larafin search:import Genre
```

Outside Docker, run the same commands with the binary: `./target/release/larafin search:index Item`, then `./target/release/larafin search:import Item`, `Person` and `Genre`.

### First start

On a new database Larafin creates no account. The Compose file runs `larafin migrate --force` before the server starts, then `/web` opens the setup wizard: language, first administrator, libraries, settings, remote access, and finish. Until the first account exists, `/web` and `/web/login` redirect to the wizard, and anyone who can reach the port can create the administrator. Finish setup before you expose the port, or publish it on loopback only (`127.0.0.1:8096:8096`).

Importing a Jellyfin installation creates the accounts instead, so the wizard does not appear (see below).

For a headless install there is no password variable. Create the first account over HTTP before anyone else does, then close the wizard:

```sh
curl -X POST http://localhost:8096/Startup/User -H 'Content-Type: application/json' -d '{"Name": "admin", "Password": "<choose-a-password>"}'
curl -X POST http://localhost:8096/Startup/Complete
```

## Importing a Jellyfin installation

`jellyfin:import` reads a Jellyfin 10.11 or 12 installation: its SQLite database and its config folder. The Jellyfin database is opened through a separate connection and only read; nothing is written to it. Stop Jellyfin first, and keep a backup anyway.

**What is taken over:**

- users, with their Jellyfin password hashes (passwords keep working), administrator and disabled flags, last-login dates;
- watch state: played, play count, position, favorites, last played date, chosen audio and subtitle tracks;
- libraries (name, paths, options) and their items: movies, shows, seasons, episodes, box sets, playlists, with titles, overviews, ratings, dates, studios, tags, provider ids, media streams and chapters;
- genres, people and their roles, members of collections and playlists (with playlist owners and shares);
- images, which keep pointing at Jellyfin's metadata folder and at your media folders;
- device tokens, so signed-in apps stay signed in, and API keys;
- display preferences and home sections;
- server settings (`system.xml`, `encoding.xml`, `network.xml` and the other files of Jellyfin's `config` folder).

The field-by-field list is in [docs/IMPORT.md](docs/IMPORT.md).

**Procedure with Docker Compose.** Larafin must see your media at the same path as Jellyfin did. If Jellyfin saw it at `/media`, the default compose file already does. If Jellyfin used another root, set `JELLYFIN_MEDIA_ROOT` to that root and mount your media at it.

1. Stop Jellyfin.
2. Mount Jellyfin's config folder (the one that holds `data/`, `config/`, `metadata/` and `root/`) read-only at `/jellyfin-config`, and point `JELLYFIN_DATABASE_URL` at its database. Add this to the `larafin` service of `compose.yaml` (the worker inherits it):

   ```yaml
       environment:
         JELLYFIN_DATABASE_URL: sqlite:///jellyfin-config/data/jellyfin.db?mode=ro
         SERVER_ID: <your Jellyfin server id>   # optional, keeps the apps paired
       volumes:
         - /path/to/jellyfin/config:/jellyfin-config:ro
   ```

   The image already sets `JELLYFIN_CONFIG_DIR=/jellyfin-config`. Keep this mount after the import: images are read from it.
3. Run the import **before creating any account** (the database is migrated first):

   ```sh
   docker compose run --rm larafin jellyfin:import
   docker compose up -d
   ```

   If users already exist, the command stops and asks for `--fresh`, which replaces the imported users and watch state.
4. Sign in with a Jellyfin account. Passwords are Jellyfin's; Larafin re-hashes them on the first sign-in.
5. Start a library scan from the dashboard so the library matches the disk.

Without `SERVER_ID`, Larafin draws a new server id on its first start and keeps it in `storage/app/server_id`. Set it to your Jellyfin server's id to keep the apps paired.

Outside Docker, set `JELLYFIN_DATABASE_URL`, `JELLYFIN_CONFIG_DIR`, `JELLYFIN_SETTINGS_DIR` (the folder of `system.xml`; empty means `config/` under the config folder) and `JELLYFIN_MEDIA_ROOT` in `.env`, then run `larafin jellyfin:import`.

### Going back to Jellyfin

`jellyfin:export` rebuilds a Jellyfin installation from Larafin's data, in three steps. Start from a new Jellyfin that ran once and was stopped, with the same data and media paths as the old one, and point `JELLYFIN_DATABASE_URL` at its database.

1. With Jellyfin stopped, `jellyfin:export` writes users, keys and display preferences.
2. With Jellyfin running, `jellyfin:export --server=<url>` sends the dashboard settings, creates the libraries, waits for the scan, then recreates collections and playlists.
3. With Jellyfin stopped again, `jellyfin:export` writes the watch state.

Devices and sessions are not recreated: each app signs in once more. Details are in [docs/IMPORT.md](docs/IMPORT.md).

## Extensions

Extensions are WebAssembly components. They can add to the web interface (script, stylesheet, and slots such as `admin.links`, the administration menu) and to the server through the hooks their manifest declares: routes, scheduled tasks, events, subtitle search, playback decisions, segments, and the hooks below. They declare the permissions they need, and a call outside them fails. They reload when their folder changes. The server installs the bundled ones on start. The extension interface is described in [`wit/extension.wit`](wit/extension.wit), and [`extensions/sdk`](extensions/sdk) is a Rust SDK for writing them.

New hooks:

- `login`: anyone's requests to `/web/login/<id>/...` get the extension's sign-in pages; the answer can sign the browser in through the `sign-in` call (permission `auth`).
- `auth`: decides whether a user name and password sign in: yes, no, or leave the decision to larafin.
- `lyrics`: the lyrics of a track, as LRC or plain text.
- `metadata`: fields and images merged into an item at refresh.

| Permission | Allows |
| --- | --- |
| `http` | Outgoing HTTP requests to a full URL (`fetch`) |
| `api` | larafin's own API, as the signed-in user of the request |
| `admin` | The same API as an administrator, when the request has no user (such as creating an account on sign-in) |
| `media` | Frames, frame strips and audio fingerprints of an item's video |
| `segments` | Replacing the segments an extension gave an item |
| `auth` | Signing a browser in from a `login` page |
| `network` | TCP and UDP sockets and name lookups, for protocols other than HTTP, such as LDAP |
| `mail` | Sending e-mails through the server's mailer (`send-mail`): 1 to 50 recipients, sent from the server's sender address |

| Bundled extension | What it does |
| --- | --- |
| `anilist` (AniList) | Anime metadata from AniList: overview, score, genres, tags, studios and artwork |
| `auto-collections` (Auto collections) | Collections kept in step with rules on tags, genres, studios, people, title, year and ratings |
| `badges` (Poster badges) | Quality, language, genre, rating, age, people, studio, status and direct-play badges on posters, each in a corner you choose |
| `custom-tabs` (Custom tabs) | Tabs in the navigation, set by the administrator: a link to a web page or a Markdown page, for everyone or some users |
| `enhanced` (Enhancements) | Small improvements of the web client, each one switched on by the user in the preferences: keyboard shortcuts, a random title button |
| `episode-list` (Episode list) | A button in the player lists the season's episodes, with their progress, and plays the one chosen |
| `fanart` (Fanart.tv) | Logos, backgrounds, banners, thumbnails, discs and posters from fanart.tv. Disabled by default |
| `ldap` (LDAP) | Signs users in against an LDAP directory, creates their account at the first sign-in, and grants administrator rights by filter. Disabled by default |
| `lastfm` (Last.fm) | Each user links a Last.fm account: now playing, scrobbles (queued when Last.fm is out of reach), and loved tracks imported as favourites |
| `listenbrainz` (ListenBrainz) | Each user pastes a ListenBrainz token: playing now and listens, with MusicBrainz ids, queued when ListenBrainz is out of reach |
| `mdblist` (MDBList) | Each MDBList list chosen by the administrator becomes a collection of the library's matching movies and series, kept in step |
| `merge-versions` (Merge versions) | Groups the movies with the same TMDB or IMDb id, and the same episodes, into one item with several versions, on demand or after each scan; and splits them back |
| `newsletter` (Newsletter) | E-mails a digest of the movies, episodes and albums added since the last one, daily or weekly. Disabled by default |
| `lrclib` (LRCLIB) | Synced or plain lyrics of a track from LRCLIB |
| `omdb` (OMDb) | IMDb rating, and Rotten Tomatoes or Metacritic critic rating, of movies and series from OMDb, on refresh. Disabled by default |
| `oidc` (OpenID Connect) | Signs users in with an OpenID Connect provider; its groups decide who may sign in and who is an administrator. Disabled by default |
| `opensubtitles` (OpenSubtitles) | Subtitle search and download from OpenSubtitles.com. Disabled by default |
| `playback-stats` (Playback statistics) | Keeps each playback and shows administrators the statistics: time per user, top items, days, hours, kinds and clients |
| `prometheus` (Prometheus) | Users, items, sessions, streams, libraries and version as Prometheus metrics, for administrators |
| `reports` (Reports) | A sortable table of the library for administrators, with filters for items missing an overview, a poster, ids or subtitles, and CSV export of the items and of the activity log |
| `recommendations` (Recommendations) | Home page shelves picked for each user, mixed with the library's own shelves, with popularity data from TMDB |
| `scrub-frames` (Frames of the video) | Pictures of the video around the position you seek to |
| `seerr` (Seerr) | Seerr's rows, search results, request status and recommendations in the web client. Disabled by default |
| `segments` (Segments) | Intros, recaps, credits and previews, from chapter names, TheIntroDB, SkipDB, and by comparing the episodes of a season |
| `sleep-timer` (Sleep timer) | Fades out and pauses playback after a delay or at the end of the video |
| `simkl` (Simkl) | Each user links a Simkl account by PIN: movies and episodes watched to the end are marked watched there |
| `smart-playlists` (Smart playlists) | Each user's rules fill a playlist that follows the library, refreshed on every scan, each play and every six hours |
| `spotlight` (Spotlight) | A carousel of featured movies and series at the top of the home page |
| `stream-limit` (Stream limit) | Caps the streams played at once, per account and for the whole server |
| `themes` (Themes) | Colour themes of the web client: a default for everyone, a choice per user in the preferences, and an optional custom stylesheet |
| `tmdb-collections` (TMDb Collections) | Groups a movie's TMDB collection (a saga) into a larafin collection, once a day. Disabled by default |
| `trailer` (Trailers on cards) | Plays the local or YouTube trailer inside a card |
| `trakt` (Trakt) | Scrobbles each user's playback to Trakt live, and marks as played what they watched there, every six hours. Disabled by default |
| `tvdb` (TheTVDB) | Overviews, ratings, networks, artwork and episode numbering of TheTVDB on series, seasons and episodes. Disabled by default |
| `tvmaze` (TVmaze) | Series, season and episode metadata from TVmaze, without an API key |
| `user-ratings` (User ratings) | Half-star ratings per user on movies, series, episodes and albums, with the server's average and a page of one's own |
| `watchlist` (Watchlist) | Movies and series to watch later, apart from the favorites, on a page of their own; a movie watched to the end leaves the list |
| `webhooks` (Webhooks) | New items, and optionally playback and user events, posted to Discord, Slack, ntfy, Gotify, Telegram or any URL. Disabled by default |
| `where-to-watch` (Where to watch) | The streaming services offering a movie or series in the user's country, from TMDB and JustWatch (needs a TMDB key) |

Example Prometheus scrape target: `https://<host>/extensions/prometheus/api/metrics?ApiKey=<key>`.

## Results

Larafin is measured against Jellyfin and [Ferrofin](https://github.com/mangoleaf/ferrofin), another Rust implementation of Jellyfin built on the same idea. The numbers show an order of magnitude. They are not a ranking.

### Speed and memory against Jellyfin and Ferrofin

**Method.** A scripted client opens the screens of the web app the way a person does (home, movie list, movie page, series page, search, start of playback) and replays every request of each screen. Three phases of 120 seconds each: 1, 5 and 25 screens per second. AMD Ryzen 9 9950X3D, each server pinned to 8 cores with an 8 GiB limit, test library of 691 movies, 170 series and 7,313 episodes. Versions: Jellyfin 12.4.0, Ferrofin v1.5.0, Larafin v0.1.0 run with the settings of its `compose.yaml` (jemalloc `MALLOC_CONF`, PostgreSQL 18 with `shared_buffers=32MB` and `wal_level=minimal`), with the database search (default) and with the embedded engine (`SEARCH_ENGINE=embedded`). Larafin was measured on 14 December 2026; the Jellyfin and Ferrofin columns come from the run of 11 December 2026, with the same method, test library and versions.

Median time to display a screen at 5 screens per second, in milliseconds (lower is better):

| Screen | Jellyfin | Ferrofin | Larafin SQLite | Larafin SQLite + embedded | Larafin PostgreSQL | Larafin PostgreSQL + embedded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home | 53 | 14 | 5 | 5 | 5 | 5 |
| Movies | 40 | 11 | 7 | 6 | 8 | 7 |
| Movie page | 46 | 6 | 5 | 5 | 5 | 5 |
| Series page | 46 | 8 | 7 | 6 | 6 | 6 |
| Search | 63 | 7 | 5 | 4 | 3 | 3 |
| Start of playback | 36 | 6 | 4 | 4 | 4 | 4 |

| | Jellyfin | Ferrofin | Larafin SQLite | Larafin SQLite + embedded | Larafin PostgreSQL | Larafin PostgreSQL + embedded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold start (restart to first authenticated screen) | 3,351 ms | 312 ms | 45 ms | 54 ms | 108 ms | 101 ms |
| CPU time per screen, at 5 screens per second | 145 ms | 18.5 ms | 9.2 ms | 7.6 ms | 8.6 ms | 8.5 ms |
| Memory, peak under load | 283 MiB | 121 MiB | 104 MiB | 109 MiB | 420 MiB | 401 MiB |
| Memory, idle | 211 MiB | 91 MiB | 67 MiB | 67 MiB | 395 MiB | 372 MiB |

The PostgreSQL memory figures count Larafin and its PostgreSQL server together, as both run in the measured unit. Most of it is PostgreSQL: one backend per connection, 32 connections by default. `pipeline_lanes=8` lowers it (see [the settings](#choosing-the-database)). The embedded engine keeps its index on disk and maps it into memory; the figures count only anonymous memory, so the page cache it uses is not included.

Larafin's responses differ slightly from Jellyfin's on some requests (some fields of an item, one extra episode in a list, the images a screen requests), so the bench marks those cells as not strictly identical work.

### Per-route throughput (wrk)

**Method.** AMD Ryzen 9 9950X3D. Each server is started as in the screen bench above (pinned to 8 cores, 8 GiB limit, same test library, 30,294 people) and `wrk` runs on 16 other cores. 32 connections, 5 seconds per route after 2 seconds of warm-up, authenticated JSON responses. Each figure is the mean of 2 rounds, the second in reverse order. Versions: Jellyfin 12.4.0 and Ferrofin v1.5.0 (official images), Larafin v0.1.0 on `laravel-rust` 0.3.0 built with ThinLTO, on SQLite and on PostgreSQL 18, with the database search or the embedded engine. All columns were measured on 14 December 2026.

Requests per second (higher is better):

| Route | Jellyfin | Ferrofin | Larafin SQLite | Larafin SQLite + embedded | Larafin PostgreSQL | Larafin PostgreSQL + embedded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Movie page, `/Items/{id}` | 130 | 4,940 | 24,100 | 24,140 | 18,880 | 18,470 |
| 50 movies, `/Items?IncludeItemTypes=Movie&Limit=50` | 219 | 1,552 | 4,851 | 7,802 | 6,086 | 7,287 |
| Latest additions, `/Items/Latest` | 134 | 543 | 5,887 | 4,762 | 5,945 | 4,986 |
| Resume, `/UserItems/Resume` | 167 | 10,370 | 3,995 | 4,014 | 5,111 | 5,058 |
| Next up, `/Shows/NextUp` | 1,060 | 2,512 | 12,790 | 12,790 | 15,460 | 15,240 |
| All episodes of a show (1,118) | 61 | 201 | 510 | 522 | 585 | 579 |
| Search "the", `/Search/Hints` | 270 | 268 | 1,209 | 8,012 | 2,900 | 7,746 |
| Search "star", `/Search/Hints` | 296 | 588 | 1,437 | 9,002 | 7,971 | 8,877 |
| Search "star" in movies and series, `/Items?searchTerm=` | 391 | 2,600 | 2,780 | 8,438 | 6,516 | 8,840 |
| PlaybackInfo | 2,948 | 18,940 | 41,480 | 40,990 | 36,160 | 35,720 |
| Ping, `/System/Info/Public` | 64,260 | 38,780 | 498,800 | 487,500 | 487,700 | 493,500 |

Median latency (lower is better):

| Route | Jellyfin | Ferrofin | Larafin SQLite | Larafin SQLite + embedded | Larafin PostgreSQL | Larafin PostgreSQL + embedded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Movie page | 231 ms | 6.4 ms | 1.3 ms | 1.3 ms | 1.6 ms | 1.6 ms |
| Latest additions | 209 ms | 57 ms | 5.3 ms | 6.6 ms | 5.2 ms | 6.2 ms |
| All episodes of a show | 485 ms | 157 ms | 61 ms | 60 ms | 48 ms | 49 ms |
| Search "star", `/Search/Hints` | 97 ms | 52 ms | 22 ms | 3.4 ms | 3.7 ms | 3.4 ms |

**Embedded engine.** It answers searches and browsing from an index built into the binary, so searching needs no extra service. With SQLite it multiplies the search throughput by 3 to 7; with PostgreSQL, whose own search is already fast, it gains most on common words ("the": 2.7 times). Routes that read the database whatever the engine (item pages, playback, next up) do not change.

**Caveats.**

- The watch states are not the same in every server's copy of the test library, so "next up" and "resume" do not return the same number of items on every server: Larafin returns 46 items to resume, and the number Jellyfin and Ferrofin return on that route was not checked.
- Memory use is not compared in this table; see the screen bench above.
- A synthetic benchmark does not tell the whole story. Real apps mix requests, images and playback, and a library of another shape gives other numbers.
- Ferrofin is a serious project with the same goal as Larafin, and its numbers are far above Jellyfin's. We cite it with respect.

### Code size

Lines of code, without comments or blank lines (counted with `tokei`, December 2026). The framework is not counted for Larafin, as the .NET runtime and libraries are not counted for Jellyfin.

| | Jellyfin | Ferrofin | Larafin |
| --- | ---: | ---: | ---: |
| Server, with its tests | 262,000 (C#) | 667,000 (Rust, SQL) | 46,500 (Rust) |
| Web interface | 116,000 (jellyfin-web) | uses jellyfin-web | 30,900 (SolidJS, TypeScript, CSS) |
| Bundled extensions | — | — | 2,900 |

### Adopting an existing Jellyfin database

`jellyfin:import` reads a Jellyfin 10.11 or 12 database; the code handles both layouts in [`src/jellyfin/import/`](src/jellyfin/import). The fields it takes over are listed in [docs/IMPORT.md](docs/IMPORT.md). The repository has no adoption matrix per version yet. The round trip with Jellyfin 12.4 (import, then `jellyfin:export` back) gave 53 of 54 checks identical. No import has been checked against a Jellyfin 10.11 database yet.

### Answering like Jellyfin

[`tools/fidelity`](tools/fidelity) is a bench that replays reads, streams and actions against a reference Jellyfin 12.4 server and against Larafin, then reports the differences. [`tools/fidelity/run.sh`](tools/fidelity/run.sh) runs it. It needs both servers, the reference's admin key file, ffmpeg and ffprobe, and it writes its report to a folder that git ignores. The run of 2026-12-04 found 327 reads, 44 streams and 55 actions identical on SQLite and PostgreSQL. The differences that remain are classified in [`tools/fidelity/rules.json`](tools/fidelity/rules.json).

## Feature status

Done: the code is there and reachable through the API or the web interface. Partial: some of it is missing. Not yet: no code.

| Area | Status | Notes |
| --- | --- | --- |
| Setup wizard and first account | Done | `src/jellyfin/api/startup.rs`, `resources/js/pages/Wizard` |
| Sign-in, device tokens, API keys | Done | `src/jellyfin/auth.rs`, `src/jellyfin/api/users.rs` |
| Quick Connect | Done | `src/jellyfin/api/quick_connect.rs` |
| Forgotten password | Done | PIN file on the server, local network only, as in Jellyfin |
| Users and policies | Done | `src/jellyfin/api/users.rs`, `src/policies/` |
| Libraries, scan, real-time folder monitoring | Done | `src/scan.rs`, `src/monitor.rs`, `library:scan` |
| Browse, search and filters | Done | `src/jellyfin/api/browse.rs`, `src/jellyfin/api/search.rs` |
| Images | Partial | Items and users; genre, studio and music genre images return none |
| Direct play | Done | `/Videos/{id}/stream`, `/Audio/{id}/stream` |
| HLS transcoding | Done | `src/hls.rs`, ffmpeg through `FFMPEG` |
| Hardware encoding | Partial | NVENC, VAAPI, QSV and AMF in `src/hls/hardware.rs`, tested with a fake ffmpeg; RKMPP, VideoToolbox and V4L2M2M not implemented |
| Live TV: M3U, XMLTV, HDHomeRun | Done | `src/jellyfin/live_tv/` |
| DVR: timers, series timers, recordings | Done | `src/jellyfin/live_tv/recorder.rs`, `src/jellyfin/api/recordings.rs` |
| Sessions, playstate, remote control | Done | `src/jellyfin/api/remote.rs`, `GET /socket` in `src/jellyfin/socket.rs` |
| SyncPlay | Done | `src/jellyfin/syncplay.rs`; groups live in memory, as in Jellyfin |
| Trickplay | Done | `src/jellyfin/api/trickplay.rs`, `src/jobs/trickplay.rs` |
| Subtitles: external, uploaded | Done | `src/jellyfin/api/subtitles.rs`; remote search returns nothing, as Jellyfin has no built-in provider |
| Lyrics | Done | `.lrc` or `.txt` beside the track, or uploaded; no remote lyric provider, as in Jellyfin |
| Chapters | Partial | Chapter images from `src/jobs/chapter_images.rs`; the chapter list is not verified |
| Media segments (intros, credits) | Done | Through the `segments` extension |
| Music: artists, albums, songs | Done | `src/scan/music.rs`, `src/jellyfin/api/music.rs` |
| Music metadata: TheAudioDB, MusicBrainz | Done | `src/jellyfin/api/music_providers.rs` |
| Movie metadata: TMDB, OMDb | Done | `src/config/services.rs`, `src/jellyfin/api/metadata.rs` |
| Metadata: TheTVDB, fanart.tv | Not yet | Only ids and names in the code |
| Local metadata: NFO, sidecar images, OPF | Done | `src/scan/nfo.rs`, `src/scan/sidecar.rs`, `src/scan/opf.rs`, `src/xml.rs` |
| Photos and books | Done | `src/scan/photos.rs`, `src/scan/books.rs`, `Slideshow` and `Reader` pages |
| Playlists and collections | Done | `src/jellyfin/api/playlists.rs`, `src/jellyfin/api/collections.rs` |
| Scheduled tasks | Done | `src/jellyfin/api/tasks.rs`; the library scan runs every 12 hours |
| Backup and restore | Done | `src/jellyfin/api/backup.rs` |
| Jellyfin import and export | Done | `src/jellyfin/import/`, `src/jellyfin/export/` |
| Extensions (WebAssembly) | Done | `src/extensions/`, `wit/extension.wit`, `extensions/` |
| Jellyfin .NET plugins | Not yet | `/Plugins` answers an empty list; extensions take their place |
| LDAP authentication | Not yet | No code |
| DLNA and SSDP discovery | Not yet | UDP auto-discovery on port 7359 is done (`src/jellyfin/discovery.rs`) |

Empty answers: `/Plugins`, `/Packages`, `/Repositories`, `/web/ConfigurationPages` and `/Channels/Features` return empty lists. The Jellyfin routes are declared in [`src/jellyfin/routes.rs`](src/jellyfin/routes.rs).

## Observability

Larafin logs through the framework, to stderr:

- `LOG_LEVEL` sets the level (default `info`) and takes filters such as `info,app=debug`.
- `LOG_FORMAT=json` writes one JSON object per line for a log collector. The default is `text`.
- There is no metrics endpoint: no `/metrics` route. `enable_metrics` exists only as a Jellyfin setting.
- OpenTelemetry: the framework can export spans behind its `opentelemetry` feature, which this build does not enable. The commented `OTEL_*` lines in `.env.example` have no effect yet.

## Architecture

Larafin is one Rust crate, `larafin`, with helper crates in `macros/` and `extensions/`. Everything that speaks Jellyfin lives in `src/jellyfin/`; the rest of the code has its own domain model (items, libraries, users, live TV) and follows the framework's conventions: handlers, models, migrations, jobs and console commands. Migrations use the schema builder, with SQL only for partial indexes and data backfills, and run on SQLite and PostgreSQL. The web interface is SolidJS pages rendered through Inertia.

```
src/             the server: app.rs (setup), routes/, http/ (web handlers, middleware), models/, config/
src/jellyfin/    the Jellyfin adapter: API, auth, import, export, live TV
src/scan/        library scanning: files, NFO, artwork, music, photos, books
src/hls/         HLS transcoding through ffmpeg, and hardware encoder selection
src/extensions/  host for WebAssembly extensions
src/jobs/        queued jobs: scans, trickplay, guide refresh
src/openapi/     the API description (route:openapi)
resources/js/    SolidJS pages and components (atoms, molecules, organisms, templates)
database/        migrations, schema and seeders
extensions/      bundled WebAssembly extensions, and sdk, the Rust SDK to write them
wit/             extension.wit, the contract between the server and an extension
macros/          larafin-macros: attribute macros for model serialization
patches/         local fixes to laravel-rust, listed in patches/README.md
lang/            interface translations (en, fr)
tools/           fidelity bench, OpenAPI client generation, i18n check
storage/         runtime data: database, caches, transcodes, extensions (git-ignored)
```

## Building from source

You need stable Rust (1.99 or newer, edition 2024) and Node 22. At runtime Larafin calls `ffmpeg` and `ffprobe` (set `FFMPEG` and `FFPROBE`; the Docker image uses jellyfin-ffmpeg).

```sh
npm ci && npm run build      # web interface, into public/
cargo build --release        # the server, ThinLTO
cargo build --profile dist   # full LTO, what the Docker image uses
```

Copy `.env.example` to `.env`, set `APP_KEY`, then run:

```sh
./target/release/larafin migrate
./target/release/larafin serve
./target/release/larafin queue:work   # in a second terminal
```

The extensions are built to WebAssembly (`wasm32-wasip2`) with `extensions/build.sh`. Run the tests with `cargo test`.

Prebuilt binaries are attached to each release on GitHub (Linux x86_64 and arm64, macOS x86_64 and arm64, Windows x86_64). The Docker image is multi-architecture.

## Bugs are expected

Larafin is young, and the Jellyfin API is large. You will find bugs: a screen that does not load, an app that behaves differently, a route that is slower than it should be. That is expected at this stage, and every report helps.

- **Report it.** Open an issue with what you did, what happened, what you expected, the Larafin version, and the app you used (with its version). For a difference with Jellyfin, say what Jellyfin does in the same case. Logs and the failing request help a lot.
- **Slow is a bug too.** If a screen or a request feels slow, report it like any other bug, with the route and the size of your library.
- **Or fix it.** Pull requests are welcome; see [Contributing](#contributing).

## Contributing

Larafin is in beta.

- Open an issue before a pull request, describing the change or the Jellyfin behaviour it touches. Pull requests need an issue first.
- Before a pull request, run `cargo fmt`, `cargo clippy --all-targets` and `cargo test`. The integration tests build into one binary (`tests/main.rs`); filter them by name, for example `cargo test --test suite jellyfin_items`.
- For the web interface, run `npm run check` and `npm run types:check`.
- Jellyfin-specific code stays in `src/jellyfin/`.
- If Larafin behaves differently from Jellyfin, open an issue with the current and expected behaviour, the Jellyfin version and the app you used.

## License

Larafin is licensed under the GNU General Public License, version 2. See [LICENSE](LICENSE).

## Credits

Thanks to the [Jellyfin](https://jellyfin.org) project: the API this server implements, the apps it works with, and the jellyfin-ffmpeg build its Docker image ships all come from their work. Thanks also to the Laravel team for [Laravel for Rust](https://github.com/laravel/rust-framework), and to [Ferrofin](https://github.com/mangoleaf/ferrofin) for the same idea seen from another side.
