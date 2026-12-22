#!/usr/bin/env bash
# The Steam gameplay trailer from the `record` capture: the frames (30 fps game clock, RTX 3090)
# encoded with NVENC (h264_nvenc; no CPU fallback), an end card from the header capsule, and the
# game's own sound: each take's --audio-out mix (music pad, rolling, clacks, chimes, UI) cut to its
# frames by the game times the run logs. One fixed gain (GAIN_DB) and a peak limiter: a loudness
# normaliser would pump the quiet menu up and back down. 1920x1080 H.264 + AAC MP4, as Steam asks.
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
i=0; k=0; : > "$TMP/audio.txt"
for t in $TAKES; do
  FR=$OUT/record-$t/frames; [ -d "$FR" ] || { echo "take $t: none, skipped"; continue; }
  c=0; for f in $(ls "$FR" | grep '\.png$' | sort); do ln -s "$FR/$f" "$TMP/$(printf %06d $i).png"; i=$((i+1)); c=$((c+1)); done
  # The take's sound: from the first "recording true" game time, measured from the recorder's start.
  LOG=$(sed 's/\x1b\[[0-9;]*m//g' "$OUT/record-$t/run.log" 2>/dev/null || true)
  on=$(grep -aoP 'tour recording true at frame \d+ game time \K[0-9.]+' <<<"$LOG" | head -1)
  t0=$(grep -aoP 'audio recording starts at game time \K[0-9.]+' <<<"$LOG" | head -1)
  dur=$(awk "BEGIN{print $c/30}")
  seg=$TMP/a$(printf %02d $k).wav; k=$((k+1))
  if [ -n "$on" ] && [ -n "$t0" ] && [ -f "$OUT/record-$t/take.wav" ]; then
    ss=$(awk "BEGIN{d=$on-$t0; print (d<0?0:d)}")
    ffmpeg -v error -y -i "$OUT/record-$t/take.wav" -af "atrim=start=$ss:duration=$dur,asetpts=N/SR/TB,apad=whole_dur=$dur,aformat=sample_rates=48000:channel_layouts=stereo" "$seg"
    echo "take $t: $c frames, sound from $ss s"
  else
    ffmpeg -v error -y -f lavfi -t "$dur" -i anullsrc=r=48000:cl=stereo "$seg"
    echo "take $t: $c frames, no sound recorded (silence)"
  fi
  echo "file '$seg'" >> "$TMP/audio.txt"
done
# The end card: three seconds of silence after the last take's sound.
ffmpeg -v error -y -f lavfi -t 3 -i anullsrc=r=48000:cl=stereo "$TMP/zend.wav"; echo "file '$TMP/zend.wav'" >> "$TMP/audio.txt"
ffmpeg -v error -y -f concat -safe 0 -i "$TMP/audio.txt" -c:a pcm_s16le "$TMP/sound.wav"
n=$i
[ "$n" -gt 60 ] || { echo "only $n frames: run capture.sh OUT record first"; exit 1; }
echo "$n frames ($(( n / 30 )) s) + 3 s end card -> $MP4 (h264_nvenc)"
ffmpeg -v error -y -framerate 30 -i "$TMP/%06d.png" -loop 1 -t 3 -framerate 30 -i "$CARD" -i "$TMP/sound.wav" \
  -filter_complex "[0:v]scale=1920:1080:flags=neighbor,format=yuv420p,fade=t=in:st=0:d=0.5,fade=t=out:st=$(awk "BEGIN{print $n/30-0.5}"):d=0.5[a];\
[1:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=0x1a1430,format=yuv420p,fade=t=in:st=0:d=0.5,fade=t=out:st=2.4:d=0.6[b];\
[a][b]concat=n=2:v=1:a=0[v];\
[2:a]volume=${GAIN_DB:-8}dB,alimiter=limit=0.84:level=false,afade=t=in:d=0.4,afade=t=out:st=$(awk "BEGIN{print $n/30+1.8}"):d=1.2[s]" \
  -map "[v]" -map "[s]" -shortest -c:v h264_nvenc -preset p6 -rc vbr -cq 19 -b:v 12M -maxrate 20M -profile:v high -r 30 -c:a aac -b:a 128k -movflags +faststart "$MP4"
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate -show_entries format=duration -of compact "$MP4"
