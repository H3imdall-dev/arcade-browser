#!/bin/bash
# Runs inside the arm64 container. /src = the browser source (read only), /out = where the .deb goes.
set -eo pipefail
rsync -a --delete --exclude target --exclude node_modules --exclude '/android' --exclude '/tools' \
      --exclude '.cargo' --exclude '/tests' /src/ /work/
cd /work
npm ci --no-audit --no-fund 2>&1 | tail -2
export CARGO_TARGET_DIR=/target CFLAGS="-DSECP256K1_STATIC -DENABLE_MODULE_ELLSWIFT=1" CXXFLAGS="-DSECP256K1_STATIC"
npx tauri build --bundles deb 2>&1 | grep -E "error|Finished|\.deb|failed" | tail -10
V=$(grep -m1 '^version' src-tauri/Cargo.toml | cut -d'"' -f2)
DEB=$(ls /target/release/bundle/deb/*_${V}_arm64.deb)
cp "$DEB" /out/
echo "built: $(basename "$DEB")"
dpkg-deb -f "$DEB" Package Version Architecture Depends | cut -c1-200
file /target/release/arcade-browser | cut -c1-120
