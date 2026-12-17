#!/usr/bin/env bash
# Native Linux x86_64 build of the Rust game (Steam Deck / SteamOS / desktop Linux), staged as a
# Steam depot folder:
#
#   ringer3d.sh            launcher (Steam's executable): finds libsteam_api.so and the assets
#   ringer-game            the binary (Vulkan through wgpu; X11, which gamescope serves on a Deck)
#   libsteam_api.so        from steamworks-sys (Steamworks SDK 1.64)
#   assets/                sky maps and sound effects
#
# Usage (from WSL or any Linux box):
#   scripts/build-linux.sh [OUT_DIR] [--no-steam] [--sniper]
#     OUT_DIR     where to stage (default rust/target-linux-depot)
#     --no-steam  build without the steam feature (runs on the null platform)
#     --sniper    build inside Valve's Steam Runtime 3 "sniper" SDK container (docker/podman),
#                 so the binary needs no newer glibc than SteamOS's runtime provides. Pulls
#                 registry.gitlab.steamos.cloud/steamrt/sniper/sdk on first use.
# CARGO_TARGET_DIR is respected. Needs libudev-dev, libasound2-dev, libx11-dev, libxkbcommon-dev.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
ws="$here/rust"
out="$ws/target-linux-depot"
features="--features steam"
sniper=0
for a in "$@"; do
  case "$a" in
    --no-steam) features="" ;;
    --sniper) sniper=1 ;;
    -*) echo "unknown option $a" >&2; exit 2 ;;
    *) out="$a" ;;
  esac
done
target_dir="${CARGO_TARGET_DIR:-$ws/target}"
triple=x86_64-unknown-linux-gnu

if [ "$sniper" = 1 ]; then
  runner="$(command -v podman || command -v docker)"
  img=registry.gitlab.steamos.cloud/steamrt/sniper/sdk:latest
  echo "building in $img"
  "$runner" run --rm -v "$here:/src" -v "${CARGO_HOME:-$HOME/.cargo}:/cargo" -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/src/rust/target-sniper \
    -w /src/rust "$img" bash -lc "curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null && . /cargo/env && cargo build --release -p ringer-game --bin ringer-game --target $triple $features"
  target_dir="$ws/target-sniper"
else
  (cd "$ws" && cargo build --release -p ringer-game --bin ringer-game --target "$triple" $features)
fi

bin="$target_dir/$triple/release/ringer-game"
[ -x "$bin" ] || { echo "no binary at $bin" >&2; exit 1; }
mkdir -p "$out/assets/sfx"
cp "$bin" "$out/ringer-game"
for a in desk culdesac grass sand ice gravel minigolf; do
  mkdir -p "$out/assets/$a"
  cp "$here/public/assets/$a/sky.hdr" "$out/assets/$a/"
done
cp "$ws/crates/ringer-audio/assets/sfx/"*.ogg "$out/assets/sfx/"
if [ -n "$features" ]; then
  # Cargo's old layout: <triple>/release/build/steamworks-sys-<hash>/out; the build-dir layout:
  # build/<triple>/release/build/steamworks-sys/<hash>/out (or similar). Accept either.
  so="$(find "$target_dir" -name libsteam_api.so -path '*steamworks-sys*' -path "*$triple*" -path '*release*' -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)"
  [ -n "$so" ] || { echo "libsteam_api.so not found under $target_dir" >&2; exit 1; }
  cp "$so" "$out/"
fi
cat > "$out/ringer3d.sh" <<'LAUNCH'
#!/bin/sh
# Steam launches this. Vulkan is wgpu's first choice on Linux; WGPU_BACKEND=gl is the fallback.
here="$(cd "$(dirname "$0")" && pwd)"
export LD_LIBRARY_PATH="$here${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export RINGER_ASSETS="${RINGER_ASSETS:-$here/assets}"
exec "$here/ringer-game" "$@"
LAUNCH
chmod +x "$out/ringer3d.sh" "$out/ringer-game"

# What the binary needs from the system. SteamOS 3 runs native games in Steam Linux Runtime 3
# ("sniper", glibc 2.31) unless the depot opts out; a binary built on a newer distro may not start
# there. Build with --sniper for release depots.
glibc="$(objdump -T "$out/ringer-game" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
echo "staged $out ($(du -sh "$out" | cut -f1)); needs $glibc"
case "$glibc" in
  GLIBC_2.2[0-9]*|GLIBC_2.3[01]|GLIBC_2.[0-9]|GLIBC_2.1[0-9]*) echo "glibc OK for Steam Runtime sniper" ;;
  *) echo "WARNING: $glibc is newer than Steam Runtime sniper's 2.31: use --sniper for a release depot" ;;
esac
