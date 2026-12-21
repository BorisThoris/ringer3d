"""Pick the store screenshots and the store-art inputs out of a capture.sh run.

    python3 -I scripts/store-shots/assemble.py <capture OUT> <upload dir> [<repo>]

Writes <upload dir>/screenshots/NN-name.png (1920x1080, Steam's gallery order) with captions.json,
and JPG copies into the repo: project-media/steam-store/screenshots/ (what the page shows) and
project-media/steam-store/art-src/ (what scripts/store-art/build.py composes capsules from).
Every pick must exist at its exact size, or nothing is written.
"""
import json
import os
import sys

from PIL import Image

CAP, UPLOAD = sys.argv[1], sys.argv[2]
REPO = sys.argv[3] if len(sys.argv) > 3 else os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))

# (store name, capture file under CAP, caption: what the shot proves; Steam shows no captions).
PICKS = [
    ("01-golf-break", "golf/arena-7-minigolf.png", "The Mini-Golf Course: the marbles scattered among bumpers, flags and cups."),
    ("02-ice-scatter", "ice-gravel/arena-5-ice.png", "The Frozen Lake: shoot again from where you stopped, with the keyboard prompts along the bottom."),
    ("03-mountain", "lawn-tail/race.png", "Marble Mountain: the start of Summit Drop, with your par times and stars on the right."),
    ("04-tower-versus", "lawn-tail/tower-versus.png", "The Tower: Ember against Pip, the Clay Kid, on the first floor, with his taunt."),
    ("05-desk-break", "desk-golf/arena-1-desk.png", "The Desk: the cross among books, pencils and coins, and a knocked-out shooter."),
    ("06-bag-legendary", "screens/reveal-legendary-native.png", "A Legendary marble out of a Marble Bag bought with earned coins; the odds are on the bag."),
    ("07-beach", "street-beach/arena-4-sand.png", "The Beach: a ring drawn in the sand."),
    ("08-quick-match", "desk-golf/setup-7-minigolf.png", "Quick match: mode, opponent, skill, field, map and your shooter, over the field you picked."),
    ("09-street", "street-beach/arena-2-culdesac.png", "The Cul-de-sac: cracked concrete and a domino run."),
    ("10-controller-aim", "padplay/pad-aim-xbox.png", "With an Xbox controller: aim line, power at 73% and the matching button prompts."),
]
# Store-art inputs (name, capture file): capsules and backgrounds compose from these.
ART = [
    ("golf", "golf/arena-7-minigolf.png"),
    ("desk", "desk-golf/arena-1-desk.png"),
    ("culdesac", "street-beach/arena-2-culdesac.png"),
    ("beach", "street-beach/arena-4-sand.png"),
    ("grass", "lawn-tail/arena-3-grass.png"),
    ("ice", "ice-gravel/arena-5-ice.png"),
    ("race", "lawn-tail/race.png"),
    ("home", "lawn-tail/home.png"),
]

missing = []
for _, src, *_ in PICKS + ART:
    p = os.path.join(CAP, src)
    if not os.path.exists(p):
        missing.append(src)
    elif Image.open(p).size != (1920, 1080):
        missing.append(f"{src} is {Image.open(p).size}, not 1920x1080")
if missing:
    sys.exit("missing or wrong size, nothing written:\n  " + "\n  ".join(missing))

shots = os.path.join(UPLOAD, "screenshots")
os.makedirs(shots, exist_ok=True)
media = os.path.join(REPO, "project-media", "steam-store")
os.makedirs(os.path.join(media, "screenshots"), exist_ok=True)
os.makedirs(os.path.join(media, "art-src"), exist_ok=True)
caps = []
for name, src, caption in PICKS:
    im = Image.open(os.path.join(CAP, src)).convert("RGB")
    im.save(os.path.join(shots, name + ".png"))
    im.save(os.path.join(media, "screenshots", name + ".jpg"), quality=92)
    caps.append({"file": name + ".png", "source": src, "caption": caption})
for name, src in ART:
    Image.open(os.path.join(CAP, src)).convert("RGB").save(os.path.join(media, "art-src", name + ".jpg"), quality=92)
with open(os.path.join(shots, "captions.json"), "w", encoding="utf-8") as f:
    json.dump(caps, f, indent=1, ensure_ascii=False)
for c in caps:
    print(c["file"], os.path.getsize(os.path.join(shots, c["file"])) // 1024, "KB")
