#!/usr/bin/env bash
# Builds the wake helper for the laptop (crates/tether-wake), on Windows with Git Bash.
# Usage: bash ci/build-wake.sh <file with the TETHER_WAKE_ values> <folder for the program>
# The values say which PC is woken. They are private: they go into the program only.
set -euo pipefail
values=$(realpath "$1"); out=$(realpath "$2")
cd "$(dirname "$0")/.."
while IFS='=' read -r name value || [[ -n $name ]]; do
  value=${value%$'\r'}
  [[ $name == TETHER_WAKE_* ]] && export "$name=$value"
done <"$values"

# No runtime DLL to install, and no path of this PC in the program.
home=$(cygpath -w "$HOME"); here=$(cygpath -w "$PWD")
separator=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static${separator}--remap-path-prefix=$home=home${separator}--remap-path-prefix=$here=tether"
cargo build --release --locked -p tether-wake
program=${CARGO_TARGET_DIR:-target}/release/tether-wake.exe
node ci/wake-check.js "$program" "$home" "$here"
mkdir -p "$out"
cp "$program" "$out/tether-wake.exe"
stat -c '%s bytes' "$out/tether-wake.exe"
sha256sum "$out/tether-wake.exe" | cut -d' ' -f1
