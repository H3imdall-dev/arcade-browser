# Building Arcade Browser

The browser is Rust (the engine) and plain HTML, CSS and JavaScript (the window, `ui/`, and the Web3 pages,
`src-tauri/web3/`). On Windows and Linux it's a [Tauri 2](https://tauri.app) app on the system's web view (WebView2,
WebKitGTK). On Android the same engine is built as a library under a small Kotlin app (`android/`).

```
arcade-browser/
  src-tauri/     the engine (Rust): mesh, wallet, Web3 pages, wallet calls, relay, updates
    src/         one module per part: mesh.rs, wallet.rs, vault.rs, provider.rs, web3.rs, relay.rs, upnp.rs, ...
    web3/        the Web3 pages (explorer, Inscribe, App Store, welcome guide) and provider.js (window.arcade)
    examples/    release.rs: the release signing tool
  ui/            the browser's own window: tabs, toolbar, sidebar (wallet, settings, ...)
  ui-src/        sources of bundled files in ui/ (the 3D model viewer)
  android/       the phone app: Kotlin shell, engine build, phone UI
  build/         linux-arm64/: the Docker builder for Linux arm64
  docs/          the wallet API and calls, pictures
  releases/      signed releases
```

## 1. Arcade's crates

The engine uses Arcade V1's own crates (`arcade-chain`, `arcade-wallet`, `arcade-mesh`, `arcade-ledger`,
`arcade-msg`, and its vendored `bitcoinconsensus`), so addresses, keys, signatures and the mesh protocol are exactly
Arcade's. Check Arcade V1 out beside the browser as **`arcade-src/`**:

```sh
git clone <Arcade V1 on Arcade Git: @strawberry/arcade-v1> arcade-src
```

Use the Arcade V1 version the release was built against. **0.1.61 was built against Arcade V1 commit `5d4eb096`**
(Arcade V1's main branch, 20 Dec 2026):

```sh
git -C arcade-src checkout 5d4eb096
```

(`releases/<version>/release.json` names the browser's own commit.)

## 2. Windows (x64)

Needs Rust (stable, MSVC), Node.js 18+, and the Visual Studio C++ build tools.

Arcade's chain database needs **libclang** for its C bindings. The simplest copy is pip's:

```sh
pip install libclang --target tools/libclang
```

Point `LIBCLANG_PATH` at it (`src-tauri/.cargo/config.toml` sets the flags Arcade's consensus library needs,
`-DSECP256K1_STATIC -DENABLE_MODULE_ELLSWIFT=1`). Then:

```sh
export LIBCLANG_PATH="$PWD/tools/libclang/clang/native"     # PowerShell: $env:LIBCLANG_PATH = "$PWD\tools\libclang\clang\native"
npm ci
npx tauri build            # the installer: src-tauri/target/release/bundle/nsis/
cd src-tauri && cargo test --release
```

## 3. Linux (x64, Debian/Ubuntu)

```sh
sudo apt install build-essential curl libwebkit2gtk-4.1-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev clang
npm ci
CFLAGS="-DSECP256K1_STATIC -DENABLE_MODULE_ELLSWIFT=1" CXXFLAGS="-DSECP256K1_STATIC" npx tauri build --bundles deb
```

The `.deb` is in `src-tauri/target/release/bundle/deb/`. The system's libclang is found by itself (if not:
`export LIBCLANG_PATH=/usr/lib/llvm-18/lib`).

### Rebuilding a release byte for byte

Each Linux x64 release is built from a clean clone of its commit (`releases/<version>/release.json` names it), so the
same steps give the same program. `.gitattributes` keeps every text file with Unix line endings on every system,
since the pages and scripts are built into the program. 0.1.61 was built with:

| | |
|---|---|
| System | Ubuntu 24.04.5 (WSL), WebKitGTK `2.52.6-0ubuntu0.24.04.2` |
| Rust | 1.100.0 (`0ef1bc386 2026-11-09`) |
| Node.js | 18.19.1 |
| Arcade V1 | `5d4eb096`, as `arcade-src/` inside the clone |
| Build path | the clone at `/home/heimy/arcade-browser-linux`, `CARGO_TARGET_DIR=/home/heimy/arcade-browser-linux-target`, cargo's home `/home/heimy/.cargo` |

The paths matter: Rust keeps source paths in the program for its error messages, so a build elsewhere differs in
those bytes only. Then compare `usr/bin/arcade-browser` inside the `.deb` (`dpkg-deb -x`) with the release's.

## 4. Linux (arm64)

Built in a throwaway arm64 Ubuntu 24.04 container, so nothing for another processor is ever added to your own system.
It needs Docker (Docker Desktop on Windows or macOS) and `arcade-src/` as in section 1:

```sh
build/linux-arm64/build.sh            # the .deb goes to dist/ (or: build/linux-arm64/build.sh <folder>)
```

The image is made the first time (`build/linux-arm64/Dockerfile`). On an x64 computer the container runs under
emulation: the first build takes a few hours, later ones much less, because the cargo downloads and the build output
are kept in two Docker volumes (`arcade-arm64-cargo`, `arcade-arm64-target`). The container is removed when it ends.

## 5. Android

Needs the Android SDK and NDK 27, JDK 17 and Gradle 8.11, in one folder (`ARCADE_ANDROID`; the scripts default to
`D:/arcade-android`). From Git Bash on Windows:

```sh
export ARCADE_ANDROID=/path/to/android-tools
android/build-engine.sh      # the engine for arm64 phones (android/build-engine.sh emu: x86_64 for the emulator)
android/build-app.sh         # the APK: $ARCADE_ANDROID/app-build/outputs/apk/release/
```

The APK is signed with the key in `android/keys/` (`arcade-browser.jks` and `signing.properties`), which is **never**
in this repository. Without it Gradle builds an unsigned APK. A phone only installs an update signed with the same key
as the version it has.

## 6. Versions

The version is in three places, kept the same: `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`.
The Android version code follows the engine's (`0.1.48` gives `1049`).

## 7. Signing a release

```sh
cargo run --release --example release -- sign <ed25519 key file> <ML-DSA seed file> <this repo> <version> "<notes>" <commit> \
  windows-x64=<setup.exe> linux-x64=<amd64 .deb> linux-arm64=<arm64 .deb> android=<.apk>
```

It copies the files to `releases/<version>/`, and writes the signed record there and as `releases/latest.json`. The
key files stay offline, outside this repository.

## 8. Tests

```sh
cd src-tauri && cargo test --release --lib
```

The unit tests need no network and no wallet. One more check is left out of the normal run because it reads a signed
release: `LATEST=../releases/latest.json REPO_DIR=.. cargo test --release --lib tool_output -- --ignored` checks that
release with the keys built into the browser.

Before a release, each build was also checked by hand: the Windows installer installed and run; the Linux `.deb`s'
version, processor and libraries (`ldd`), the arm64 one installed in an arm64 Ubuntu container; the APK installed and
run on an Android emulator.
