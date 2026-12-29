<div align="center">

<img src="resources/images/icon.png" alt="Larafin logo" width="96">

# Larafin

**A Jellyfin-compatible media server written in Rust, on the Laravel for Rust framework.**

[![License: GPL-2.0](https://img.shields.io/badge/license-GPL--2.0-blue.svg)](LICENSE)

</div>

> [!WARNING]
> **Beta.** API, schema and settings can still change. Back up your data, and your Jellyfin installation before importing it (the import only reads it).

Larafin speaks the [Jellyfin](https://github.com/jellyfin/jellyfin) 12.4 API, so the existing apps connect unchanged: web, Android, Android TV, Findroid, Swiftfin, Kodi, webOS. Rust on [Laravel for Rust](https://github.com/laravel/rust-framework) ([`laravel-rust`](https://crates.io/crates/laravel-rust) 0.3.0), SolidJS web interface. Independent project, not affiliated with Jellyfin, and built on its team's work: thank you.

[Docker Compose](#running-with-docker-compose) · [Import from Jellyfin](#importing-a-jellyfin-installation) · [Results](#results) · [Extensions](#extensions) · [DLNA](#dlna) · [Feature status](#feature-status) · [Build](#building-from-source) · [Contributing](#contributing)

## Why Larafin

A slow route is a bug, a broken app is a bug, a shortcut around the framework is a bug.

- **Jellyfin 12.4 compatible.** Same routes, JSON and auth; one crate per module of its API, in `crates/api/`.
- **Fast and light.** 7× to 185× Jellyfin's requests per second, about a third of its memory on SQLite; a web interface that shows its first card 9× sooner than jellyfin-web ([Results](#results)).
- **Small, safe code.** ORM only, no `unsafe`, no file over 1,000 lines; about 75,000 lines with web interface and tests.
- **Extensions** in WebAssembly, sandboxed by permissions, reloaded live ([Extensions](#extensions)).
- **SQLite or PostgreSQL**, same code and migrations.
- **Way in and way out:** `jellyfin:import` adopts a Jellyfin installation, `jellyfin:export` rebuilds one.

## Running with Docker Compose

Use the prebuilt image, `ghcr.io/rsman-dev/larafin`: multi-arch (amd64, arm64), built by each release with jellyfin-ffmpeg and yt-dlp inside, nothing to compile. The server and a queue worker (scans, refreshes, scheduled tasks) both run from it. Pick a database and a [search engine](#choosing-the-search-engine) below and save that block as `compose.yaml` in an empty folder; the repository's own file is PostgreSQL with database search.

```sh
mkdir larafin && cd larafin                # save the compose.yaml chosen below here
cat > .env <<EOF
APP_KEY=base64:$(openssl rand -base64 32)
DB_PASSWORD=$(openssl rand -hex 16)        # PostgreSQL only
MEILI_MASTER_KEY=$(openssl rand -hex 16)   # Meilisearch only
MEDIA_DIR=/path/to/your/media              # mounted at /media
EOF
echo tcp_bbr | sudo tee /etc/modules-load.d/bbr.conf && sudo modprobe tcp_bbr   # see "Streaming over a mobile link"
docker compose up -d                       # pulls the image, migrates, starts
```

**Updating:** `docker compose pull && docker compose up -d`; migrations run at start. `latest` follows releases: pin a version (`ghcr.io/rsman-dev/larafin:0.2.0`) to choose when to update.

**Building the image yourself** (a fork, local changes): clone the repository, replace `image: ghcr.io/rsman-dev/larafin:latest` with `build: .` in the block, then `docker compose up -d --build`. The first build takes a while (full LTO).

Then open <http://localhost:8096> and run the setup wizard. Optional: `PORT` (8096), `APP_URL`.

PostgreSQL is reached through its Unix socket and runs with `synchronous_commit` off: a power cut can lose the last second of writes, never the database. After an import or a change of engine, fill the search index once (see [Choosing the search engine](#choosing-the-search-engine)).

<details>
<summary>SQLite, database search</summary>

```yaml
# Runs the prebuilt larafin image on SQLite.
# Needs a .env beside it with APP_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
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
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
    ports: []

volumes:
  storage:
```

</details>

<details>
<summary>SQLite, embedded search</summary>

```yaml
# Runs the prebuilt larafin image on SQLite, searching through its embedded index.
# Needs a .env beside it with APP_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: sqlite
      DATABASE_URL: sqlite://storage/app/database.sqlite?mode=rwc
      SEARCH_ENGINE: embedded   # index in storage/search, no extra service
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
    ports: []

volumes:
  storage:
```

</details>

<details>
<summary>PostgreSQL, database search (this repository's <code>compose.yaml</code>)</summary>

```yaml
# Runs the prebuilt larafin image on PostgreSQL.
# Needs a .env beside it with APP_KEY and DB_PASSWORD; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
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
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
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
<summary>PostgreSQL, embedded search</summary>

```yaml
# Runs the prebuilt larafin image on PostgreSQL, searching through its embedded index.
# Needs a .env beside it with APP_KEY and DB_PASSWORD; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
    depends_on:
      db:
        condition: service_healthy
    environment:
      APP_KEY: ${APP_KEY:?set APP_KEY in .env}
      APP_URL: ${APP_URL:-http://localhost:8096}
      DB_CONNECTION: postgres
      # Through PostgreSQL's Unix socket, shared by the `pgsocket` volume: no TCP stack per query.
      DATABASE_URL: postgres://larafin:${DB_PASSWORD:?set DB_PASSWORD in .env}@localhost/larafin?host=/var/run/postgresql
      SEARCH_ENGINE: embedded   # index in storage/search, no extra service
      # jemalloc: 8 arenas returning freed pages after 1 s keep the peak memory about 40 % lower than its defaults, at the same throughput from a
      # small server to a busy one. `dirty_decay_ms:0` lowers it further for about a fifth less throughput.
      MALLOC_CONF: ${MALLOC_CONF:-narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0}
    # Migrates, then runs the command: `docker compose run --rm larafin jellyfin:import` works too.
    entrypoint: ["sh", "-c", "larafin migrate --force && exec larafin \"$$@\"", "larafin"]
    command: ["serve", "--host", "0.0.0.0", "--port", "8096"]
    ports:
      - "${PORT:-8096}:8096"
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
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

```yaml
# Runs the prebuilt larafin image on SQLite, searching through Meilisearch.
# Needs a .env beside it with APP_KEY and MEILI_MASTER_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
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
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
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

```yaml
# Runs the prebuilt larafin image on PostgreSQL, searching through Meilisearch.
# Needs a .env beside it with APP_KEY, DB_PASSWORD and MEILI_MASTER_KEY; MEDIA_DIR points at the media library.
services:
  larafin: &larafin
    image: ghcr.io/rsman-dev/larafin:latest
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
    # BBR: a stream does not slow down at each packet lost, as on a mobile link. The host needs the tcp_bbr module (see the README);
    # without it the container does not start: remove these two lines. Behind a reverse proxy, the proxy needs them too.
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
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
    command: ["queue:work", "--queue=high,default"]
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

**First start:** the wizard stays open to anyone who reaches the port until the first account exists: finish it before exposing the port, or bind `127.0.0.1:8096:8096`. Headless: `POST /Startup/User` with `{"Name":"admin","Password":"…"}`, then `POST /Startup/Complete`. A Jellyfin import creates the accounts and skips the wizard.

### Streaming over a mobile link

Linux sends with CUBIC by default, which takes each lost packet for a full link and slows down: at 2 % of loss, common on a mobile network, one connection falls to 1 or 2 Mbit/s whatever the link can carry, and the picture with it. BBR measures the link instead. On the same episode over the same phone, the stream went from 0.4 to 5 Mbit/s in two minutes, then up to 15 in 4K.

The blocks above ask for it with `net.ipv4.tcp_congestion_control: bbr`. It has to be set where the connection of the player ends:

- **Larafin reached directly:** nothing more than the block, once the host has loaded the module (`modprobe tcp_bbr`, kept across reboots by `/etc/modules-load.d/bbr.conf`).
- **Behind a reverse proxy** (Traefik, nginx, Caddy…): the proxy is what sends to the player. Give *its* container the same setting, then recreate it:

```yaml
services:
  traefik:
    sysctls:
      net.ipv4.tcp_congestion_control: bbr
```

- **Without Docker, or with `network_mode: host`:** set it on the host, `sysctl -w net.ipv4.tcp_congestion_control=bbr`, and in `/etc/sysctl.d/` to keep it.

A kernel without the module refuses the container with `failed to write sysctl net.ipv4.tcp_congestion_control`: remove the `sysctls` lines, everything else works without them.

### Choosing the database

SQLite is the default outside Docker and is as fast on small reads. PostgreSQL is faster on searches, sorted listings and Similar, for more memory (32 pipelined connections).

| Setting | Default | Effect |
|---|---|---|
| `pipeline_lanes` in `DATABASE_URL` | 32 | `&pipeline_lanes=8`: PostgreSQL 275 → 115 MiB, 10–30 % less throughput on listings and searches. |
| `shared_buffers=32MB`, `wal_level=minimal` | in `compose.yaml` | 7–20 MiB less at the same speed; no replication, back up with `pg_dump`. |
| `MALLOC_CONF` | `narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0` | Peak memory −40 % vs jemalloc defaults; `dirty_decay_ms:0` saves more for −20 % throughput. |

### Choosing the search engine

| `SEARCH_ENGINE` | Answers | Variables |
|---|---|---|
| `database` (default) | Everything, from the database. Least memory. | — |
| `embedded` | Everything, from an index built into the binary ([tantivy](https://github.com/quickwit-oss/tantivy)). Fastest search, no extra service. | `SEARCH_EMBEDDED_PATH` (`storage/search`) |
| `meilisearch` | Searches with a term; browsing stays in the database (Meilisearch caps totals at `maxTotalHits`). | `MEILISEARCH_HOST`, `MEILISEARCH_KEY` |
| `typesense` | Searches and browsing. | `TYPESENSE_HOST`, `TYPESENSE_PORT`, `TYPESENSE_PROTOCOL`, `TYPESENSE_API_KEY` |

Indexes follow every change. After switching engine or importing, fill them once (outside Docker, run `larafin` directly):

```sh
docker compose run --rm larafin search:index Item
for m in Item Person Genre; do docker compose run --rm larafin search:import $m; done
```

## Importing a Jellyfin installation

`jellyfin:import` adopts a Jellyfin 10.11 or 12 installation and only reads it. It takes users (passwords keep working), watch state, libraries and items, people, collections, playlists, images, signed-in devices, API keys, display preferences and server settings ([full list](docs/IMPORT.md)). Stop Jellyfin and back it up first.

1. Media must be at the same path as for Jellyfin (`/media` by default, otherwise set `JELLYFIN_MEDIA_ROOT`).
2. Mount Jellyfin's config folder read-only and point at its database, in the `larafin` service:

   ```yaml
       environment:
         JELLYFIN_DATABASE_URL: sqlite:///jellyfin-config/data/jellyfin.db?mode=ro
         SERVER_ID: <your Jellyfin server id>   # optional, keeps apps paired
       volumes:
         - /path/to/jellyfin/config:/jellyfin-config:ro   # keep it: images are read from it
   ```

3. Before creating any account: `docker compose run --rm larafin jellyfin:import && docker compose up -d` (`--fresh` replaces existing users).
4. Sign in with a Jellyfin account, then scan the libraries from the dashboard.

Outside Docker, set `JELLYFIN_DATABASE_URL`, `JELLYFIN_CONFIG_DIR`, `JELLYFIN_SETTINGS_DIR` and `JELLYFIN_MEDIA_ROOT` in `.env`.

**Going back:** `jellyfin:export` rebuilds a fresh Jellyfin (run once, stopped, same paths): run it with Jellyfin stopped (users, keys), with `--server=<url>` while it runs (settings, libraries, collections, playlists), then stopped again (watch state). Apps sign in once more. Details in [docs/IMPORT.md](docs/IMPORT.md).

## Extensions

WebAssembly components with declared permissions, reloaded live when their folder changes. They add to the web interface (scripts, styles, slots, filters) and to the server (routes, tasks, events, subtitles, lyrics, metadata, segments, sign-in, playback decisions). Contract: [`wit/extension.wit`](wit/extension.wit); Rust SDK: [`extensions/sdk`](extensions/sdk). Extensions that need an external service's key ship disabled.

<details>
<summary>42 bundled extensions</summary>

| Extension | What it does |
| --- | --- |
| `anilist` (AniList) | Anime metadata from AniList: overview, score, genres, tags, studios and artwork |
| `auto-collections` (Auto collections) | Collections kept in step with rules on tags, genres, studios, people, title, year and ratings |
| `badges` (Poster badges) | Quality, language, genre, rating, age, people, studio, status and direct-play badges on posters, each in a corner you choose |
| `better-playlists` (Better playlists) | Two special playlists, Watch later (videos) and Listen later (music), added from the item menu and emptied of what was played; the Playlists page shows them first, then every playlist as a home-style row with Remove from playlist in each card's menu |
| `cinema-mode` (Cinema mode) | Trailers of unwatched movies and a pre-roll before a movie, for users who turn cinema mode on |
| `continue-watching` (Remove from Continue Watching) | A menu command that takes a started title out of Continue Watching without marking it played |
| `custom-tabs` (Custom tabs) | Tabs in the navigation, set by the administrator: a link to a web page or a Markdown page, for everyone or some users |
| `enhanced` (Enhancements) | Small improvements of the web client, each one switched on by the user in the preferences: keyboard shortcuts, a random title button |
| `episode-list` (Episode list) | A button in the player lists the season's episodes, with their progress, and plays the one chosen |
| `fanart` (Fanart.tv) | Logos, backgrounds, banners, thumbnails, discs and posters from fanart.tv. Disabled by default |
| `lastfm` (Last.fm) | Each user links a Last.fm account: now playing, scrobbles (queued when Last.fm is out of reach), and loved tracks imported as favourites |
| `ldap` (LDAP) | Signs users in against an LDAP directory, creates their account at the first sign-in, and grants administrator rights by filter. Disabled by default |
| `listenbrainz` (ListenBrainz) | Each user pastes a ListenBrainz token: playing now and listens, with MusicBrainz ids, queued when ListenBrainz is out of reach |
| `lrclib` (LRCLIB) | Synced or plain lyrics of a track from LRCLIB |
| `mdblist` (MDBList) | Each MDBList list chosen by the administrator becomes a collection of the library's matching movies and series, kept in step |
| `merge-versions` (Merge versions) | Groups the movies with the same TMDB or IMDb id, and the same episodes, into one item with several versions, on demand or after each scan; and splits them back |
| `newsletter` (Newsletter) | E-mails a digest of the movies, episodes and albums added since the last one, daily or weekly. Disabled by default |
| `oidc` (OpenID Connect) | Signs users in with an OpenID Connect provider; its groups decide who may sign in and who is an administrator. Disabled by default |
| `omdb` (OMDb) | IMDb rating, and Rotten Tomatoes or Metacritic critic rating, of movies and series from OMDb, on refresh. Disabled by default |
| `opensubtitles` (OpenSubtitles) | Subtitle search and download from OpenSubtitles.com. Disabled by default |
| `pause-screen` (Pause screen) | After a few seconds of pause, the title's logo, end time, rating and overview over the dimmed picture |
| `playback-stats` (Playback statistics) | Keeps each playback and shows administrators the statistics: time per user, top items, days, hours, kinds and clients |
| `prometheus` (Prometheus) | Users, items, sessions, streams, libraries and version as Prometheus metrics, for administrators |
| `recommendations` (Recommendations) | Home page shelves picked for each user, mixed with the library's own shelves, with popularity data from TMDB |
| `reports` (Reports) | A sortable table of the library for administrators, with filters for items missing an overview, a poster, ids or subtitles, and CSV export of the items and of the activity log |
| `scrub-frames` (Frames of the video) | Pictures of the video around the position you seek to |
| `seerr` (Seerr) | Seerr's rows, search results, request status and recommendations in the web client. Disabled by default |
| `segments` (Segments) | Intros, recaps, credits and previews, from chapter names, TheIntroDB, SkipDB, and by comparing the episodes of a season |
| `simkl` (Simkl) | Each user links a Simkl account by PIN: movies and episodes watched to the end are marked watched there |
| `sleep-timer` (Sleep timer) | Fades out and pauses playback after a delay or at the end of the video |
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
| `webhooks` (Webhooks) | New items, and optionally playback and user events, posted to Discord, Slack, ntfy, Gotify, Telegram or any URL. Disabled by default |
| `where-to-watch` (Where to watch) | The streaming services offering a movie or series in the user's country, from TMDB and JustWatch |

</details>

<details>
<summary>Permissions</summary>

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

</details>

## Results

Measured against Jellyfin and [Ferrofin](https://github.com/mangoleaf/ferrofin), another Rust Jellyfin. Orders of magnitude, not a ranking.

**Web interface: first card in 59 ms, 9× sooner than jellyfin-web, with 15× less JavaScript.** Headless Chrome, cold cache, median of 5 runs; "CPU ×4 slower" throttles Chrome through DevTools.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/web-speed-dark.svg">
  <img alt="Web interface load and navigation times, Larafin web against jellyfin-web" src="docs/results/web-speed.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/web-weight-dark.svg">
  <img alt="Web interface bytes, JavaScript, requests and heap on first load" src="docs/results/web-weight.svg">
</picture>

**Screens in 3–8 ms** (Jellyfin 36–63 ms, Ferrofin 6–14 ms), replaying every request a web screen makes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/screens-dark.svg">
  <img alt="Median time to display a screen at 5 screens per second, per server" src="docs/results/screens.svg">
</picture>

**74× faster cold start, 15× less CPU per screen than Jellyfin.**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/startup-dark.svg">
  <img alt="Cold start to first authenticated screen, per server" src="docs/results/startup.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/cpu-dark.svg">
  <img alt="CPU time per screen at 5 screens per second, per server" src="docs/results/cpu.svg">
</picture>

**104 MiB peak on SQLite** (Jellyfin 283). PostgreSQL figures include the PostgreSQL server, most of it (32 backends; `pipeline_lanes=8` lowers it).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/memory-dark.svg">
  <img alt="Peak and idle memory, per server" src="docs/results/memory.svg">
</picture>

**7× to 185× Jellyfin's requests per second.** The embedded engine multiplies search throughput by 3 to 7 on SQLite.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/throughput-dark.svg">
  <img alt="Requests per second per route, per server, log scale" src="docs/results/throughput.svg">
</picture>

<details>
<summary>Method and caveats</summary>

- AMD Ryzen 9 9950X3D; each server pinned to 8 cores, 8 GiB limit; 691 movies, 170 series, 7,313 episodes, 30,294 people.
- Versions: Jellyfin 12.4.0 and Ferrofin v1.5.0 (official images), Larafin v0.1.0 (`laravel-rust` 0.3.0, ThinLTO) with the `compose.yaml` settings, PostgreSQL 18.
- Screens: a scripted client replays each web screen's requests, 120 s at 1, 5 and 25 screens/s; charts show 5/s. Larafin measured 14 Dec 2026, Jellyfin and Ferrofin 11 Dec with the same setup. Some Larafin answers differ slightly (fields, one extra episode, images), so those cells are not strictly identical work.
- Routes: `wrk` on 16 other cores, 32 connections, 5 s per route after 2 s warm-up, mean of 2 rounds (second in reverse order), all on 14 Dec 2026. Watch states differ between copies, so Resume and Next up may not return the same items.
- Memory counts anonymous memory only: the embedded index's page cache is not included.
- Data: [`docs/results/bench.json`](docs/results/bench.json); charts: `python3 tools/charts.py`.

</details>

<details>
<summary>Median route latency</summary>

| Route | Jellyfin | Ferrofin | SQLite | SQLite + embedded | PostgreSQL | PostgreSQL + embedded |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Movie page | 231 ms | 6.4 ms | 1.3 ms | 1.3 ms | 1.6 ms | 1.6 ms |
| Latest additions | 209 ms | 57 ms | 5.3 ms | 6.6 ms | 5.2 ms | 6.2 ms |
| All episodes of a show | 485 ms | 157 ms | 61 ms | 60 ms | 48 ms | 49 ms |
| Search "star" | 97 ms | 52 ms | 22 ms | 3.4 ms | 3.7 ms | 3.4 ms |

</details>

**Code size** (`tokei`, no comments or blanks, December 2026):

| | Jellyfin | Ferrofin | Larafin |
| --- | ---: | ---: | ---: |
| Server and tests | 262,000 (C#) | 667,000 (Rust, SQL) | 46,500 (Rust) |
| Web interface | 116,000 | uses jellyfin-web | 30,900 (SolidJS) |
| Bundled extensions | — | — | 2,900 |

**Jellyfin fidelity.** [`tools/fidelity`](tools/fidelity) replays requests against Jellyfin 12.4 and Larafin and diffs them: 327 reads, 44 streams and 55 actions identical (4 Dec 2026). A Jellyfin 12.4 round trip (import then export) keeps 53 of 54 checks; 10.11 imports are not tested yet.

## DLNA

Televisions, consoles and players of the local network can browse and play the libraries without an app or an account. It is off by default, as DLNA has no password: whoever is on the network sees what the account you name may see.

| Variable | Meaning |
| --- | --- |
| `DLNA_USER` | The account whose libraries are shown. Its rights apply: make one for the television to leave libraries or ratings out. Empty: no DLNA |
| `DLNA_PORT` | The port of Larafin on the local network (`8096`) |
| `DLNA_ADDRESS` | The address of this machine on the televisions' network, when it has several |

The devices find the server by multicast, which does not reach a container on Docker's own network: give the `larafin` service `network_mode: host`, and remove its `ports` and `sysctls` (set BBR on the host instead). Only the local network is answered, never a request a reverse proxy passed on.

A device is offered the file as it is, then the film converted to H.264 and AAC, which every device plays, with one text subtitle beside it.

## Feature status

<details>
<summary>Area by area: done, partial, not yet</summary>

| Area | Status | Notes |
| --- | --- | --- |
| Setup wizard and first account | Done | `crates/api/startup`, `resources/js/pages/Wizard` |
| Sign-in, device tokens, API keys | Done | `crates/services/accounts`, `crates/api/users` |
| Quick Connect | Done | `crates/api/quick-connect` |
| Forgotten password | Done | PIN file on the server, local network only, as in Jellyfin |
| Users and policies | Done | `crates/api/users`, `crates/db` |
| Libraries, scan, real-time folder monitoring | Done | `crates/services/scan`, `crates/services/monitor`, `library:scan` |
| DVD and Blu-ray folders | Done | `VIDEO_TS` and `BDMV`: the main title as one film, with its chapters and languages (`crates/formats/disc`). No menus, no encrypted discs, no `.iso` files |
| Browse, search and filters | Done | `crates/api/browse`, `crates/services/item-search` |
| Images | Partial | Items and users; genre, studio and music genre images return none |
| Direct play | Done | `/Videos/{id}/stream`, `/Audio/{id}/stream` |
| HLS transcoding | Done | `crates/streaming/hls`, ffmpeg through `FFMPEG` |
| Hardware encoding | Partial | NVENC, VAAPI, QSV and AMF: decoding, scaling and encoding on the card (`crates/streaming/hls/src/hardware`, `crates/streaming/encoder/src/gpu.rs`), and back to software when it fails. Not run on a real card yet: reports welcome. RKMPP, VideoToolbox and V4L2M2M not implemented |
| Live TV: M3U, XMLTV, HDHomeRun | Done | `crates/services/live-tv` |
| DVR: timers, series timers, recordings | Done | `crates/services/live-tv/src/recorder.rs`, `crates/api/recordings` |
| Sessions, playstate, remote control | Done | `crates/api/remote`, `GET /socket` in `crates/api/socket` |
| SyncPlay | Done | `crates/services/syncplay`; groups live in memory, as in Jellyfin |
| Trickplay | Done | `crates/api/trickplay`, `crates/services/jobs` |
| Subtitles: external, uploaded, downloaded | Done | `crates/api/subtitles`; remote search through `opensubtitles` |
| Lyrics | Done | `.lrc` or `.txt` beside the track, uploaded, or from `lrclib` |
| Chapters | Partial | Chapter images from `crates/services/jobs`; the chapter list is not verified |
| Media segments (intros, credits) | Done | Through the `segments` extension |
| Music: artists, albums, songs | Done | `crates/services/scan/src/music.rs`, `crates/api/music` |
| Music metadata: TheAudioDB, MusicBrainz | Done | `crates/services/metadata/src/music_providers` |
| Movie metadata: TMDB, OMDb | Done | `crates/core/settings`, `crates/services/metadata` |
| Metadata: TheTVDB, fanart.tv, AniList, TVmaze | Done | Extensions `tvdb`, `fanart`, `anilist`, `tvmaze` |
| Local metadata: NFO, sidecar images, OPF | Done | `crates/formats/nfo`, `crates/services/scan/src/sidecar.rs`, `crates/formats/ebook`, `crates/formats/xml` |
| Photos and books | Done | `crates/services/scan/src/photos.rs`, `crates/services/scan/src/books.rs`, `Slideshow` and `Reader` pages |
| Playlists and collections | Done | `crates/api/playlists`, `crates/api/collections` |
| Scheduled tasks | Done | `crates/api/tasks`; the library scan runs every 12 hours |
| Backup and restore | Done | `crates/api/backup` |
| Jellyfin import and export | Done | `crates/services/import`, `crates/services/export` |
| Extensions (WebAssembly) | Done | `crates/services/extensions`, `wit/extension.wit`, `extensions/` |
| Jellyfin .NET plugins | Not yet | `/Plugins` answers an empty list; extensions take their place |
| LDAP and OpenID Connect sign-in | Done | Extensions `ldap`, `oidc` |
| DLNA media server | Done | `crates/servers/dlna`, off until `DLNA_USER` is set ([DLNA](#dlna)). Sending a film to a television from Larafin (PlayTo) is not done |
| Auto-discovery on port 7359 | Done | `crates/servers/discovery` |

</details>

`/Plugins`, `/Packages`, `/Repositories`, `/web/ConfigurationPages` and `/Channels/Features` answer empty lists. Routes: the `routes.rs` of each crate of [`crates/api`](crates/api).

## Observability

Logs go to stderr: `LOG_LEVEL` (default `info`, filters like `info,app=debug`), `LOG_FORMAT=json` for a collector. Metrics come from the `prometheus` extension; OpenTelemetry is not built in yet.

## Architecture

The application, `larafin`, only assembles: each responsibility is a crate of `crates/`, in a folder per family, that registers its services, jobs, listeners and routes through its service provider, as Laravel packages do. Migrations run on SQLite and PostgreSQL.

<details>
<summary>Folders</summary>

```
src/              the application: providers, middleware, ticks, the web client's pages
crates/api/       Jellyfin's API, one crate per module
crates/services/  what the API, the jobs and the pages share: accounts, items, playback, scan, live TV, metadata
crates/streaming/ HLS, the rules that follow the link, the encoder
crates/servers/   DLNA and auto-discovery
crates/core/      settings, JSON, OpenAPI, Jellyfin's configuration documents
crates/formats/   XML, NFO, M3U, subtitles, Matroska, discs, books
crates/drivers/   the search engine and the mail transport given to the framework
crates/db/        models and migrations
resources/js/     SolidJS pages and components
extensions/       bundled extensions and the Rust SDK
wit/              extension contract
patches/          local fixes to laravel-rust (patches/README.md)
tools/            fidelity bench, charts, OpenAPI client, i18n check
```

</details>

## Building from source

Rust 1.99+ (edition 2024), Node 22, and `ffmpeg`/`ffprobe` at runtime (`FFMPEG`, `FFPROBE`).

```sh
npm ci && npm run build                  # web interface
cargo build --release                    # ThinLTO (--profile dist: full LTO, as in Docker)
extensions/build.sh                      # extensions, wasm32-wasip2
cp .env.example .env                     # then set APP_KEY
./target/release/larafin migrate && ./target/release/larafin serve
./target/release/larafin queue:work --queue=high,default      # second terminal
```

Releases ship binaries for Linux and macOS (x86_64, arm64). The server relies on Unix process signals and file modes: on Windows, run the Docker image.

## Contributing

Bugs are expected, slow is a bug too: open an issue with what you did, what happened, the version and the app. For a pull request, open an issue first, then run `cargo fmt`, `cargo clippy --all-targets`, `cargo test` (one test binary: `cargo test --test suite <name>`), `npm run check` and `npm run types:check`.

## License

GPL-2.0, see [LICENSE](LICENSE). Thanks to [Jellyfin](https://jellyfin.org) for the API, the apps and jellyfin-ffmpeg, to the Laravel team for [Laravel for Rust](https://github.com/laravel/rust-framework), and to [Ferrofin](https://github.com/mangoleaf/ferrofin).
