"""Copy the Kenney Minigolf Kit models the game uses into the crate, with their palette.

Kenney's models are coloured by UVs into one shared palette image (Textures/colormap.png,
512x512 of vertical gradient swatches). The game samples that palette per vertex, so this
keeps it as a raw 64x64 RGB file (each swatch stays 8 texels wide) rather than a PNG.

Usage: python3 -I scripts/kenney/bake.py <unzipped kenney_minigolf-kit>
Licence: Kenney Minigolf Kit 3.1, CC0 1.0 (License.txt in the kit).
"""
import shutil
import sys
from pathlib import Path

from PIL import Image

MODELS = ["windmill", "castle", "flag-large-red", "end", "straight", "tunnel-wide", "hole-round", "club-red", "club-blue"]
PALETTE = 64

kit = Path(sys.argv[1])
src = kit / "Models" / "OBJ format"
out = Path(__file__).resolve().parents[2] / "rust/crates/ringer-game/assets/models/minigolf"
out.mkdir(parents=True, exist_ok=True)
for m in MODELS:
    # Only geometry: the .mtl just names the palette, which the game knows already.
    lines = [l for l in (src / f"{m}.obj").read_text().splitlines() if not l.startswith(("mtllib", "usemtl"))]
    (out / f"{m}.obj").write_text("\n".join(lines) + "\n")
cm = Image.open(src / "Textures" / "colormap.png").convert("RGB")
# Sample texel centres, nearest: the gradients stay, no blending across swatch edges.
step = cm.width // PALETTE
small = Image.new("RGB", (PALETTE, PALETTE))
for y in range(PALETTE):
    for x in range(PALETTE):
        small.putpixel((x, y), cm.getpixel((x * step + step // 2, y * step + step // 2)))
(out / "colormap.rgb").write_bytes(small.tobytes())
shutil.copy(kit / "License.txt", out / "License.txt")
print("wrote", len(MODELS), "models and the palette to", out)
