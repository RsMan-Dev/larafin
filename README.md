# Larafin

A minimal media server compatible with Jellyfin clients, built with Laravel for Rust and Inertia + Solid.

See `docs/PLAN.md`. Licensed under the GNU GPL v2 (see `LICENSE`).

## Running with Docker Compose

Write a `.env` beside `compose.yaml` with `APP_KEY` (`base64:` and 32 random bytes in base64), `DB_PASSWORD`,
and `MEDIA_DIR` (the media library), then `docker compose up -d`. It builds larafin from the repository with
full LTO (`--profile dist`) and runs it on PostgreSQL at http://localhost:8096.
