#!/usr/bin/env bash
# Store screenshots of the Rust game: every capture job the store page and the store art draw on,
# run one after another at 1920x1080 on the GPU (WSL: Dozen Vulkan through gpu-vulkan, queued by
# gpuq; the job aborts if the adapter is not the RTX 3090). Then run assemble.py.
#
#   scripts/store-shots/capture.sh [OUT] [job ...]     (default OUT: /mnt/d/agent-work/ringer3d/store-shots)
#
# Jobs (all by default): desk-golf street-beach ice-gravel lawn-tail race screens padplay closeup.
# Extra jobs: golf, gravel (one field each, to retake a field whose match step stuck), hotseat
# (a pass-and-play match, both seats shooting), photo (photo mode: enter, move, save, back),
# record (the trailer's takes, one process each, every frame into OUT/record-<take>/frames;
# trailer.sh joins and encodes them).
# Each job is its own process: Dozen runs out of memory after about seven screens in one run.
# BIN overrides the game binary (default: the shared dev build). Logs: OUT/<job>/run.log.
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-/mnt/d/agent-work/ringer3d/store-shots}; shift || true
BIN=${BIN:-/home/vd/agent-repos/ringer3d-wt/target-shared/debug/ringer-game}
ASSETS=${RINGER_ASSETS:-/mnt/d/agent-work/ringer3d/2026-12-19-ui-identity/assets}
JOBS=("$@"); [ ${#JOBS[@]} -eq 0 ] && JOBS=(desk-golf street-beach ice-gravel lawn-tail race screens padplay closeup)

run() { # name size env... -- args...
  local name=$1 size=$2; shift 2
  local envs=(); while [ "$1" != "--" ]; do envs+=("$1"); shift; done; shift
  local dir=$OUT/$name; rm -rf "$dir"; mkdir -p "$dir"
  # A fresh copy of the seed save each run: the coach has been seen and is off, so no tip boxes.
  cp -r "$REPO/scripts/store-shots/seed-data" "$dir/data"
  # Queue while the shared machine is full (load under 48, 3 GB available; the takes run on
  # a fixed game clock, so they need no steady frames).
  local w=0 l m
  while :; do
    l=$(cut -d' ' -f1 /proc/loadavg); m=$(awk '/MemAvailable/{print int($2/1048576)}' /proc/meminfo)
    [ "${l%.*}" -lt 48 ] && [ "$m" -ge 3 ] && break
    w=$((w+1)); [ $w -gt 360 ] && { echo "== $name: the machine stayed full for an hour, not run"; return; }
    sleep 10
  done
  echo "== $name ($size) $(date +%T) load $(cut -d' ' -f1 /proc/loadavg)"
  ( cd "$REPO/rust/crates/ringer-game" && unset DISPLAY WAYLAND_DISPLAY PULSE_SERVER &&
    env RINGER_ASSETS="$ASSETS" WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1 XDG_RUNTIME_DIR=/run/user/$(id -u) \
      GPUQ_JOB_MB=3072 WGPU_BACKEND=vulkan RAYON_NUM_THREADS=4 RUST_LOG=info,wgpu_hal=warn,wgpu_core=warn,naga=warn \
      "${envs[@]}" gpuq timeout "${TIMEOUT:-900}" gpu-vulkan nice "$BIN" "$@" --out "$dir" --size "$size" --data "$dir/data" --mute > "$dir/run.log" 2>&1 )
  local log; log=$(sed 's/\x1b\[[0-9;]*m//g' "$dir/run.log")
  # Fail closed on a software adapter (lavapipe, llvmpipe): the shots would not be the game's.
  # (Bevy's AdapterInfo line; the match and race modes also log their own "adapter" line.)
  if ! grep -q 'name: "Microsoft Direct3D12 (NVIDIA GeForce RTX 3090)"' <<<"$log"; then
    echo "   no RTX 3090 adapter in the log: shots discarded"; rm -rf "$dir"/*.png "$dir/frames"; return
  fi
  grep -aiE 'panick|tour stuck|device lost' <<<"$log" | tail -2 | sed 's/^/   /'
  echo "   $(ls "$dir" | grep -c '\.png$') shots: $(ls "$dir" | grep '\.png$' | tr '\n' ' ')"
}

for j in "${JOBS[@]}"; do
  case $j in
    desk-golf)    run "$j" 1920x1080 RINGER_TOUR_ARENAS=1,7 RINGER_TOUR_TAIL=0 -- --tour ;;
    street-beach) run "$j" 1920x1080 RINGER_TOUR_ARENAS=2,4 RINGER_TOUR_TAIL=0 -- --tour ;;
    ice-gravel)   run "$j" 1920x1080 RINGER_TOUR_ARENAS=5,6 RINGER_TOUR_TAIL=0 -- --tour ;;
    golf)         run "$j" 1920x1080 RINGER_TOUR_ARENAS=7 RINGER_TOUR_TAIL=0 -- --tour ;;
    gravel)       run "$j" 1920x1080 RINGER_TOUR_ARENAS=6 RINGER_TOUR_TAIL=0 -- --tour ;;
    hotseat)      run "$j" 1920x1080 RINGER_TOUR_HOTSEAT=1 -- --tour ;;
    photo)        run "$j" 1920x1080 RINGER_TOUR_PHOTO=1 -- --tour ;;
    record)       for t in ${TAKES:-home 7 1 4 2 race}; do TIMEOUT=${TIMEOUT:-5400} run "record-$t" 1920x1080 RINGER_TOUR_RECORD=1 RINGER_TOUR_RECORD_TAKE=$t -- --tour --audio-out "$OUT/record-$t/take.wav"; done ;;
    # One film take for pixel-trailer: FILM_NAME, the tour's take (FILM_TAKE) and RINGER_FILM_* (film.rs).
    film)         TIMEOUT=${TIMEOUT:-1800} run "$FILM_NAME" 1920x1080 RINGER_TOUR_RECORD=1 RINGER_TOUR_RECORD_TAKE="$FILM_TAKE" -- --tour --audio-out "$OUT/$FILM_NAME/take.wav" ;;
    spin)         TIMEOUT=${TIMEOUT:-1800} run "$FILM_NAME" 1920x1080 -- --scene closeup ;;
    lawn-tail)    run "$j" 1920x1080 RINGER_TOUR_ARENAS=3 -- --tour ;;
    race)         run "$j" 1920x1080 -- --mode race --autoplay ;;
    screens)      run "$j" 1920x1080 -- --mode screens --tour ;;
    padplay)      run "$j" 1920x1080 RINGER_PAD_AUTOPLAY=xbox -- --autoplay ;;
    closeup)      run "$j" 3840x2160 -- --scene closeup --frames 60 ;;
    *) echo "unknown job $j" ;;
  esac
done
