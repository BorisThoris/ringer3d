#!/usr/bin/env bash
# Films the pixel trailer's takes (edit.py cuts them): each its own process, two at a time, 60 fps
# game clock, no HUD, cameras and shots from ringer-game's film.rs. About 700 MB of frames a take.
#
#   scripts/store-shots/pixel-trailer/shoot.sh OUT [take ...]      (default: every take below)
set -u
HERE=$(cd "$(dirname "$0")" && pwd); OUT=${1:?where the takes go}; shift
CAP=$HERE/../capture.sh
export RINGER_FILM_CLEAN=1 RINGER_FILM_FPS=60
# name field camera place power
TAKES="desk-chase 1 chase 0.0 0.95
desk-low 1 low 0.55 1.0
street-low 2 low 0.5 1.0
street-chase 2 chase 0.6 1.0
lawn-orbit 3 orbit 0.5 1.0
beach-orbit 4 orbit 0.55 1.0
beach-low 4 low 0.6 1.0
ice-top 5 top 0.5 1.0
gravel-low 6 low 0.45 1.0
golf-chase 7 chase 0.0 1.0
golf-top 7 top 0.4 1.0"
SPINS="spin-a ember,blackhole,comet
spin-b dragon,gold,thunder
spin-c candy,aurora,sunset"
# Marble Mountain, race seconds from and to: the snowy start, the boost pads, the leap off the waterfall.
RACES="race-a 3 7
race-b 18.5 22.5
race-c 27.2 31.2"
# A take is good when the shot's first hits are marbles, hard, soon and in frame (the maps are random:
# a cone or a book can stand in the way). `clean TAKE`: exit 0 if so.
clean() {
  python3 - "$OUT/$1/run.log" <<'P'
import re, sys
t = open(sys.argv[1], errors='ignore').read()
ev = [(k, int(f), int(x), int(y), int(s)) for k, f, x, y, s in re.findall(r'film (\S+) f=(\d+) x=(-?\d+) y=(-?\d+) s=(\d+)', t)]
shot = next((e[1] for e in ev if e[0] == 'shot'), None)
hits = [e for e in ev if e[0].startswith('hit') and shot is not None and shot < e[1] < shot + 40 and e[4] > 40]
ok = len(hits) >= 2 and all(h[0] == "hit-marble" for h in hits[:2]) and hits[0][4] > 70 and 100 < hits[0][2] < 1820 and 60 < hits[0][3] < 1040
if sys.argv[1].split('/')[-2] == 'desk-low':     # "THIRTEEN TARGETS": the whole cross, untouched
    ok = ok and next((e[2] for e in ev if e[0] == 'shot'), 0) == 13
print('  ', sys.argv[1].split('/')[-2], 'clean' if ok else 'blocked', len(hits), 'hits')
sys.exit(0 if ok else 1)
P
}
one() {
  local row; row=$(grep "^$1 " <<<"$TAKES")
  if [ -n "$row" ]; then set -- $row
    for _ in 1 2 3 4 5 6; do
      FILM_NAME=$1 FILM_TAKE=$2 RINGER_FILM_CAM=$3 RINGER_FILM_PLACE=$4 RINGER_FILM_POWER=$5 "$CAP" "$OUT" film
      clean "$1" && break
    done
  elif row=$(grep "^$1 " <<<"$SPINS"); then set -- $row
    FILM_NAME=$1 RINGER_FILM_MARBLES=$2 RINGER_FILM_SPIN=${SPIN_FRAMES:-150} "$CAP" "$OUT" spin
  elif row=$(grep "^$1 " <<<"$RACES"); then set -- $row      # short runs: the driver ran out of memory in a long one
    FILM_NAME=$1 FILM_TAKE=race RINGER_FILM_FROM=$2 RINGER_FILM_TO=$3 "$CAP" "$OUT" film
  else echo "unknown take $1"; fi
}
# One block, read whole before it runs: editing this file mid-run can't make bash lose its place and refilm.
{
[ $# -gt 0 ] || set -- $(cut -d' ' -f1 <<<"$TAKES"$'\n'"$SPINS"$'\n'"$RACES")
for t in "$@"; do
  while [ "$(jobs -rp | wc -l)" -ge 2 ]; do wait -n; done
  one "$t" &
  sleep 2
done
wait
exit
}
