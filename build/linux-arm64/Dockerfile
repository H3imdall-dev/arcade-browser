# Arcade Browser: Linux arm64 builder. A real arm64 Ubuntu 24.04 in Docker (under emulation on an x64 computer).
# Made once:   docker build --platform linux/arm64 -t arcade-browser-arm64 build/linux-arm64
# Each build:  build/linux-arm64/build.sh (starts a container, builds the .deb, removes the container)
FROM --platform=linux/arm64 ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential curl ca-certificates pkg-config file rsync git clang libclang-dev \
      libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev librsvg2-dev libsoup-3.0-dev libayatana-appindicator3-dev \
      nodejs npm \
    && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
ENV PATH=/root/.cargo/bin:$PATH
COPY build-inside.sh /usr/local/bin/build-inside.sh
RUN chmod +x /usr/local/bin/build-inside.sh
WORKDIR /work
