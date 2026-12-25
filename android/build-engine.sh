#!/usr/bin/env bash
# The engine for phones (arm64) and, with "emu", Android's emulator on this PC (x86_64). From Git Bash.
set -e
cd "$(dirname "$0")/engine"
export PATH="$PATH:$HOME/.cargo/bin"
A="${ARCADE_ANDROID:-D:/arcade-android}"
NDK="$A/sdk/ndk/27.2.12479018"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$A/target}"
BIN=$NDK/toolchains/llvm/prebuilt/windows-x86_64
OUT="$PWD/../app/src/main/jniLibs"
build() { # rust target, abi, clang's name
  local t=$1 u=${1//-/_} U
  U=$(echo "$u" | tr a-z A-Z)
  export "CC_$u=$BIN/bin/clang.exe" "CXX_$u=$BIN/bin/clang++.exe" "AR_$u=$BIN/bin/llvm-ar.exe" "RANLIB_$u=$BIN/bin/llvm-ranlib.exe"
  # (Files and functions in sections of their own, so what the app doesn't use is left out.)
  local f="--target=${3}26 -DSECP256K1_STATIC -ffunction-sections -fdata-sections"
  export "CFLAGS_$u=$f -DENABLE_MODULE_ELLSWIFT=1" "CXXFLAGS_$u=$f"
  export "CARGO_TARGET_${U}_LINKER=$BIN/bin/clang.exe"
  export "CARGO_TARGET_${U}_RUSTFLAGS=-Clink-arg=--target=${3}26 -Clink-arg=-Wl,-z,max-page-size=16384 -Clink-arg=-Wl,--gc-sections"
  export "BINDGEN_EXTRA_CLANG_ARGS_$u=--target=${3}26 --sysroot=$BIN/sysroot -resource-dir=$BIN/lib/clang/18"
  # (So the C length in its tables is Rust's usize.)
  export "BINDGEN_EXTRA_CLANG_ARGS_$u=$(eval echo \$BINDGEN_EXTRA_CLANG_ARGS_$u) -include stddef.h -D__kernel_size_t=size_t -D__kernel_ssize_t=long -D__kernel_ptrdiff_t=long"
  cargo rustc --release --lib --crate-type cdylib --target "$t"
  mkdir -p "$OUT/$2"
  cp "${CARGO_TARGET_DIR:-$A/target}/$t/release/libarcade_browser_lib.so" "$OUT/$2/"
  cp "$BIN/sysroot/usr/lib/$3/libc++_shared.so" "$OUT/$2/"
  "$BIN/bin/llvm-strip.exe" "$OUT/$2/"*.so
  ls -l "$OUT/$2"
}
if [ "$1" = emu ]; then build x86_64-linux-android x86_64 x86_64-linux-android; else build aarch64-linux-android arm64-v8a aarch64-linux-android; fi
