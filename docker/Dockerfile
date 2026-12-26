# PatinaPlayer without a screen, for a server. docker/README.md says how to
# run it. To build it, from the top of the repository:
#
#   docker build -f docker/Dockerfile -t patinaplayer .

FROM rust:slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
    git make gcc libc6-dev curl nasm pkg-config clang libasound2-dev libgnutls28-dev zlib1g-dev
WORKDIR /src
# FFmpeg on its own first: it only builds again when this or the version
# in Cargo.lock changes.
COPY Cargo.lock ./
COPY packaging/build-ffmpeg.sh packaging/
RUN bash packaging/build-ffmpeg.sh && rm -rf target/ffmpeg-src
COPY . .
# The version it says it is.
ARG VERSION=
RUN PATINA_VERSION="$VERSION" PKG_CONFIG_PATH=/src/target/ffmpeg-static/lib/pkgconfig \
    cargo build --release -p patina-headless --features static-ffmpeg

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
        libasound2t64 libgnutls30t64 ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/patinaplayer-headless /usr/local/bin/
# Settings, library and cache, when it's a whole player.
ENV XDG_CONFIG_HOME=/config XDG_DATA_HOME=/config/data XDG_CACHE_HOME=/config/cache
VOLUME /config
EXPOSE 7373
CMD ["patinaplayer-headless"]
