#!/usr/bin/env bash
# Builds the PC installer with LLVM's Windows tools, and stops if a program in it
# has the fault that kept 0.6.1 from starting (see pe-check.py).
#
# Needs: llvm-mingw (LLVM_MINGW, default /opt/llvm-mingw), NSIS, 7z, the Tauri CLI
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

# The camera part goes into the program. A profile of its own: a panic in it must not end the
# camera service of Windows.
cargo build -p tether-camera --profile camera-dll --target "$target" --locked
camera=${CARGO_TARGET_DIR:-$PWD/target}/$target/camera-dll/tether_camera.dll
python3 -I ci/pe-check.py "$camera"
# It only copies pictures: no network, and nothing that is not on every Windows.
if llvm-readobj --coff-imports "$camera" | grep -iE 'Name: (libunwind|libc\+\+|ws2_32|winhttp|wininet)'; then
  echo "FAIL the camera part asks for that" >&2
  exit 1
fi
gives=$(llvm-readobj --coff-exports "$camera" | awk '/Name:/ {print $2}' | sort | xargs)
if [[ $gives != "DllCanUnloadNow DllGetClassObject" ]]; then
  echo "FAIL the camera part gives other names: $gives" >&2
  exit 1
fi
clsid=$(grep -oE 'CLSID\\\{[0-9A-F-]+\}' app/installer-hooks.nsh | head -1)
if [[ -z $clsid ]] || ! grep -qF "$clsid" crates/tether-control/src/camera_files.rs; then
  echo "FAIL the uninstaller looks for another camera part" >&2
  exit 1
fi
export TETHER_CAMERA_DLL=$camera

rm -rf "$out/bundle"
(cd app && "$TAURI" build --target "$target" --no-bundle)
shopt -s nullglob
programs=("$out/tether.exe" "$out"/*.dll)
python3 -I ci/pe-check.py "${programs[@]}"
# The web view's loader is a DLL with these tools, and Tauri's installer only adds it
# by itself for the GNU target. Without it the app does not start at all.
resources="{\"bundle\":{\"resources\":{\"$out/WebView2Loader.dll\":\"WebView2Loader.dll\"}}}"
(cd app && "$TAURI" bundle --target "$target" --config "$resources")

# Every DLL the build itself produced, and the app asks for, must be in the installer.
installer=("$out"/bundle/nsis/*-setup.exe)
inside=$(7z l -ba "${installer[0]}" | awk '{print $NF}')
for dll in $(llvm-readobj --coff-imports "$out/tether.exe" | awk '/Name:/ {print $2}'); do
  if [[ -e "$out/$dll" ]] && ! grep -qxF "$dll" <<<"$inside"; then
    echo "FAIL $dll is needed by tether.exe and is not in the installer" >&2
    exit 1
  fi
  # The toolchain's own runtime is linked into the program; a DLL of it would not be there.
  if [[ $dll == libunwind* || $dll == libc++* ]]; then
    echo "FAIL tether.exe asks for $dll" >&2
    exit 1
  fi
done
ls -l "${installer[0]}"
