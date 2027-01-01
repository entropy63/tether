#!/usr/bin/env bash
# Builds the wake helper (crates/tether-wake), on Windows with Git Bash.
# Usage: bash ci/build-wake.sh <folder for the program>
# It is the file for everybody and knows no PC. On the PC to wake it makes its own copy.
set -euo pipefail
mkdir -p "$1"; out=$(realpath "$1")
cd "$(dirname "$0")/.."

# No runtime DLL to install, and no path of this PC in the program.
home=$(cygpath -w "$HOME"); here=$(cygpath -w "$PWD")
separator=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static"
paths=()
hide() { # <path> <what the program says instead>; of two that fit, the later one counts
  paths+=("$1")
  CARGO_ENCODED_RUSTFLAGS+="${separator}--remap-path-prefix=$1=$2"
}
hide "$home" home
hide "$here" tether
# These may be anywhere, also on another drive.
[[ -z ${CARGO_HOME:-} ]] || hide "$(cygpath -aw "$CARGO_HOME")\\registry\\src" crates
[[ -z ${RUSTUP_HOME:-} ]] || hide "$(cygpath -aw "$RUSTUP_HOME")" rust
[[ -z ${CARGO_TARGET_DIR:-} ]] || hide "$(cygpath -aw "$CARGO_TARGET_DIR")" target
cargo build --release --locked -p tether-wake
program=${CARGO_TARGET_DIR:-target}/release/tether-wake.exe
node ci/wake-check.js "$program" "${paths[@]}"
cp "$program" "$out/tether-wake.exe"
stat -c '%s bytes' "$out/tether-wake.exe"
sha256sum "$out/tether-wake.exe" | cut -d' ' -f1
