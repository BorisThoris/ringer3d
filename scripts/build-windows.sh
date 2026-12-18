#!/usr/bin/env bash
# Windows x86_64 build of the Rust game, cross-compiled with MinGW (from WSL or any Linux box) and
# staged as a Steam depot folder:
#
#   ringer-game.exe              the game (Vulkan by default; WGPU_BACKEND=dx12 for DirectX 12)
#   dxcompiler.dll, dxil.dll     Microsoft's DirectX shader compiler (rust/redist/windows-x64):
#                                DX12 prepares the first field in seconds instead of minutes
#   THIRD-PARTY-NOTICES-DXC.txt  the notices those two DLLs must ship with
#   steam_api64.dll              from steamworks-sys (with the steam feature)
#   assets/                      sky maps and sound effects (found beside the exe)
#
# Usage:
#   scripts/build-windows.sh [OUT_DIR] [--no-steam]
#     OUT_DIR     where to stage (default rust/target-windows-depot)
#     --no-steam  build without the steam feature (runs on the null platform)
# CARGO_TARGET_DIR is respected. Needs the x86_64-pc-windows-gnu rust target and mingw-w64.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
ws="$here/rust"
out="$ws/target-windows-depot"
features="--features steam"
for a in "$@"; do
  case "$a" in
    --no-steam) features="" ;;
    -*) echo "unknown option $a" >&2; exit 2 ;;
    *) out="$a" ;;
  esac
done
target_dir="${CARGO_TARGET_DIR:-$ws/target}"
triple=x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}"

(cd "$ws" && cargo build --release -p ringer-game --bin ringer-game --target "$triple" $features)

exe="$target_dir/$triple/release/ringer-game.exe"
[ -f "$exe" ] || { echo "no binary at $exe" >&2; exit 1; }
redist="$ws/redist/windows-x64"
(cd "$redist" && sha256sum -c --quiet SHA256SUMS) || { echo "redist DLLs do not match $redist/SHA256SUMS" >&2; exit 1; }
mkdir -p "$out/assets/sfx"
cp "$exe" "$out/ringer-game.exe"
install -m 0644 "$redist/dxcompiler.dll" "$redist/dxil.dll" "$redist/THIRD-PARTY-NOTICES-DXC.txt" "$out/"
for a in desk culdesac grass sand ice gravel minigolf; do
  mkdir -p "$out/assets/$a"
  cp "$here/public/assets/$a/sky.hdr" "$out/assets/$a/"
done
cp "$ws/crates/ringer-audio/assets/sfx/"*.ogg "$out/assets/sfx/"
if [ -n "$features" ]; then
  dll="$(find "$target_dir" -name steam_api64.dll -path '*steamworks-sys*' -path "*$triple*" -path '*release*' -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)"
  [ -n "$dll" ] || { echo "steam_api64.dll not found under $target_dir" >&2; exit 1; }
  cp "$dll" "$out/"
fi
echo "staged $out ($(du -sh "$out" | cut -f1))"
