#!/bin/bash
# A Linux arm64 build of Arcade Browser, in a throwaway Docker container:  build/linux-arm64/build.sh [output folder]
# Needs Docker (Desktop on Windows/macOS) and Arcade's crates checked out as arcade-src/ (BUILDING.md, section 1).
# The image is made the first time. The container is removed when it ends (--rm); the image and two caches (cargo
# downloads, build output) stay for next time. The .deb goes to the output folder (default: dist/ in the repository).
# On an x64 computer the container runs under emulation: the first build takes a few hours, later ones much less.
set -eo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT="${1:-$ROOT/dist}"; mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
# (Git Bash: Docker wants Windows paths.)
win() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
docker image inspect arcade-browser-arm64 >/dev/null 2>&1 || docker build --platform linux/arm64 -t arcade-browser-arm64 "$(win "$HERE")"
MSYS_NO_PATHCONV=1 docker run --rm --platform linux/arm64 \
  -v "$(win "$ROOT"):/src:ro" -v "$(win "$OUT"):/out" \
  -v arcade-arm64-cargo:/root/.cargo/registry -v arcade-arm64-target:/target \
  arcade-browser-arm64 build-inside.sh
