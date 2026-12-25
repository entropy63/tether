#!/usr/bin/env bash
# Builds the PC installer with LLVM's Windows tools, and stops if a program in it
# has the fault that kept 0.6.1 from starting (see pe-check.py).
#
# Needs: llvm-mingw (LLVM_MINGW, default /opt/llvm-mingw), NSIS, the Tauri CLI
# (TAURI, default "tauri"), and `rustup target add x86_64-pc-windows-gnullvm`.
# A build made here is still not ready until it has started on real Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
LLVM_MINGW=${LLVM_MINGW:-/opt/llvm-mingw}
TAURI=${TAURI:-tauri}
target=x86_64-pc-windows-gnullvm
export PATH="$LLVM_MINGW/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
# Everything in one file: no runtime DLL from the toolchain to ship.
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static"
out=${CARGO_TARGET_DIR:-$PWD/target}/$target/release

rm -rf "$out/bundle"
(cd app && "$TAURI" build --target "$target" --no-bundle)
shopt -s nullglob
programs=("$out/tether.exe" "$out"/*.dll)
python3 -I ci/pe-check.py "${programs[@]}"
(cd app && "$TAURI" bundle --target "$target")
ls -l "$out"/bundle/nsis/*.exe
