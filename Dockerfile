# syntax=docker/dockerfile:1

FROM node:22-trixie-slim AS front
WORKDIR /src
COPY package.json package-lock.json ./
RUN npm ci
COPY vite.config.ts uno.config.ts tsconfig.json ./
COPY resources resources
COPY lang lang
COPY public public
RUN npm run build

FROM rust:1-trixie AS back
# .cargo/config.toml points the target dir outside the repository; the image keeps it in its cache mount.
ENV CARGO_TARGET_DIR=/src/target
# dist (full LTO) for published images; test deployments pass --build-arg PROFILE=fast (no LTO, incremental).
ARG PROFILE=dist
WORKDIR /src
# Only what the binary is built from: a front-end change keeps this layer cached.
COPY Cargo.toml Cargo.lock build.rs ./
COPY .cargo .cargo
COPY patches patches
COPY macros macros
COPY crates crates
COPY database database
COPY resources/jellyfin resources/jellyfin
COPY tests tests
COPY wit wit
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --profile $PROFILE --locked && cp target/$PROFILE/larafin /usr/local/bin/larafin

# The extensions shipped with larafin, built to WebAssembly; the server installs them on start.
# The encoder without restarts links the FFmpeg libraries: built on Debian's 7.1 headers, run on jellyfin-ffmpeg's.
FROM rust:1-trixie AS encoder
RUN apt-get update && apt-get install -y --no-install-recommends clang libclang-dev pkg-config libavcodec-dev libavformat-dev \
    libavfilter-dev libavdevice-dev libswscale-dev libswresample-dev libavutil-dev
WORKDIR /src
COPY crates/streaming/encoder .
RUN --mount=type=cache,target=/usr/local/cargo/registry cargo build --release --locked

FROM rust:1-trixie AS extensions
ENV CARGO_TARGET_DIR=/src/extensions/target
WORKDIR /src
RUN rustup target add wasm32-wasip2
COPY wit wit
COPY extensions extensions
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/extensions/target \
    sh extensions/build.sh --locked

# yt-dlp's standalone build, for the trailers the extensions keep: YouTube changes often, Debian's package lags behind it.
# Unpacked (the .zip build): the single-file one unpacks itself at every run, 1.3 s of a trailer's wait instead of 0.6.
FROM alpine AS ytdlp
ARG TARGETARCH
RUN wget -qO /yt-dlp.zip "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux$([ "$TARGETARCH" = arm64 ] && echo _aarch64).zip" \
    && unzip -q /yt-dlp.zip -d /yt-dlp && mv /yt-dlp/yt-dlp_linux* /yt-dlp/yt-dlp && chmod 755 /yt-dlp/yt-dlp

# Debian with jellyfin-ffmpeg alone, from Jellyfin's apt repository: the ffmpeg its clients expect, without the .NET server.
FROM debian:trixie-slim
ADD --chmod=644 https://repo.jellyfin.org/jellyfin_team.gpg.key /etc/apt/keyrings/jellyfin.asc
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates fonts-dejavu-core \
    && printf 'Types: deb\nURIs: https://repo.jellyfin.org/debian\nSuites: trixie\nComponents: main\nSigned-By: /etc/apt/keyrings/jellyfin.asc\n' > /etc/apt/sources.list.d/jellyfin.sources \
    && apt-get update && apt-get install -y --no-install-recommends jellyfin-ffmpeg7 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=ytdlp /yt-dlp /opt/yt-dlp
RUN ln -s /opt/yt-dlp/yt-dlp /usr/local/bin/yt-dlp
WORKDIR /app
COPY --from=back /usr/local/bin/larafin /usr/local/bin/larafin
COPY --from=encoder /src/target/release/larafin-encoder /usr/local/bin/larafin-encoder
COPY --from=front /src/public public
COPY resources/views resources/views
COPY --from=extensions /src/storage/extensions resources/extensions
# SERVER_PORT matches the served port: extensions call the API back through it. SESSION_LIFETIME (minutes idle, 30 days) keeps browsers signed in
# across deployments, as Jellyfin device tokens never expire.
# MALLOC_CONF: 8 jemalloc arenas returning freed pages after 1 s cut the peak memory under load by about 40 %, at the same throughput.
ENV APP_ENV=production APP_DEBUG=false SERVER_PORT=8096 SESSION_LIFETIME=43200 \
    MALLOC_CONF=narenas:8,dirty_decay_ms:1000,muzzy_decay_ms:0 \
    LARAFIN_ENCODER=/usr/local/bin/larafin-encoder FFMPEG=/usr/lib/jellyfin-ffmpeg/ffmpeg FFPROBE=/usr/lib/jellyfin-ffmpeg/ffprobe \
    MEDIA_ROOT=/media JELLYFIN_CONFIG_DIR=/jellyfin-config LOG_CHANNEL=daily,stderr
VOLUME /app/storage
EXPOSE 8096
ENTRYPOINT ["larafin"]
CMD ["serve", "--host", "0.0.0.0", "--port", "8096"]
