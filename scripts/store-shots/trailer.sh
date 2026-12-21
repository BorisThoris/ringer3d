#!/usr/bin/env bash
# The Steam gameplay trailer from the `record` capture: the frames (30 fps game clock, RTX 3090)
# encoded with NVENC (h264_nvenc; no CPU fallback), an end card from the header capsule, and a
# silent stereo track (the recorded run is muted). 1920x1080 H.264 MP4, as Steam asks.
#
#   scripts/store-shots/trailer.sh [OUT] [MP4]
#     OUT: the capture folder (default /mnt/d/agent-work/ringer3d/store-shots; takes in
#          OUT/record-<take>/frames, joined in TAKES order)
#     MP4: default OUT/ringer3d-trailer.mp4
set -euo pipefail
REPO=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-/mnt/d/agent-work/ringer3d/store-shots}
MP4=${2:-$OUT/ringer3d-trailer.mp4}
# (Field 5, ice: on 2026-12-21 the bot cleared the ring before the player's turn; left out.)
TAKES=${TAKES:-home 7 1 4 2 race}
CARD=$REPO/project-media/steam-art-v2/header_capsule.png
# Fail closed: NVENC must work (no libx264 on the CPU).
ffmpeg -v error -f lavfi -i color=black:s=256x256:d=0.1 -c:v h264_nvenc -f null - || { echo "h264_nvenc unavailable: not encoding on the CPU"; exit 1; }
# The takes' frames, renumbered into one sequence (a take that is missing is skipped).
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
i=0
for t in $TAKES; do
  FR=$OUT/record-$t/frames; [ -d "$FR" ] || { echo "take $t: none, skipped"; continue; }
  c=0; for f in $(ls "$FR" | grep '\.png$' | sort); do ln -s "$FR/$f" "$TMP/$(printf %06d $i).png"; i=$((i+1)); c=$((c+1)); done
  echo "take $t: $c frames"
done
n=$i
[ "$n" -gt 60 ] || { echo "only $n frames: run capture.sh OUT record first"; exit 1; }
echo "$n frames ($(( n / 30 )) s) + 3 s end card -> $MP4 (h264_nvenc)"
ffmpeg -v error -y -framerate 30 -i "$TMP/%06d.png" -loop 1 -t 3 -framerate 30 -i "$CARD" -f lavfi -t "$(( n / 30 + 4 ))" -i anullsrc=r=48000:cl=stereo \
  -filter_complex "[0:v]scale=1920:1080:flags=neighbor,format=yuv420p,fade=t=in:st=0:d=0.5,fade=t=out:st=$(awk "BEGIN{print $n/30-0.5}"):d=0.5[a];\
[1:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x1a1430,format=yuv420p,fade=t=in:st=0:d=0.5,fade=t=out:st=2.4:d=0.6[b];\
[a][b]concat=n=2:v=1:a=0[v]" \
  -map "[v]" -map 2:a -shortest -c:v h264_nvenc -preset p6 -rc vbr -cq 19 -b:v 12M -maxrate 20M -profile:v high -r 30 -c:a aac -b:a 128k -movflags +faststart "$MP4"
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate -show_entries format=duration -of compact "$MP4"
