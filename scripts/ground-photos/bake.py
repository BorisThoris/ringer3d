"""Bake CC0 photo textures into the fields' pixel-art detail maps.

Each field's ground tile is painted in Rust (arena_look::paint) and redrawn in the field's
few-shade ramp. A detail map here is the photo's fine structure only (cells, cracks, grain,
pebbles): greyscale, its large-scale lighting removed, 128x128 like the tile, levelled to the
full 0..255 range and stored raw. paint() multiplies it into the painted texel, so the
hand-made motifs (planks, slabs, stripes) stay and the photo adds detail a script would not.

    python3 bake.py <raw-dir>    # the downloaded sources; see SOURCES below and assets/ground/SOURCES.md

The raw downloads stay out of the repo (D:/agent-work/ringer3d/2026-12-20-cc0-assets/raw).
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

SIZE = 128
OUT = Path(__file__).resolve().parents[2] / "rust/crates/ringer-game/assets/ground"

# Grass and gravel keep the painter alone: their photos (leafy_grass, clean_pebbles) shrink to
# fine static at 128 texels a tile, which reads worse than the painted clumps.
# field: (source file under the raw dir, quarter turns, repeats across the tile, high-pass radius)
SOURCES = {
    "desk": ("polyhaven/wood_table_001.jpg", 1, 1, 24),
    "culdesac": ("polyhaven/asphalt_02.jpg", 0, 1, 20),
    "sand": ("polyhaven/sand_01.jpg", 0, 1, 16),
    "ice": ("ambientcg/Ice003/Ice003_1K-JPG_Color.jpg", 0, 1, 24),
}


def wrap_blur(img: Image.Image, radius: float) -> Image.Image:
    """A Gaussian blur that wraps at the edges (the sources tile), so the tile stays seamless."""
    w, h = img.size
    big = Image.new(img.mode, (w * 3, h * 3))
    for i in range(3):
        for j in range(3):
            big.paste(img, (i * w, j * h))
    return big.filter(ImageFilter.GaussianBlur(radius)).crop((w, h, 2 * w, 2 * h))


def bake(raw: Path, name: str, src: str, turns: int, reps: int, hp: float) -> np.ndarray:
    img = Image.open(raw / src).convert("L")
    if turns:
        img = img.rotate(90 * turns, expand=True)
    side = SIZE // reps
    # Shrink a 3x3 tiling and keep the middle, so the filter wraps and the tile stays seamless.
    w, h = img.size
    big = Image.new("L", (w * 3, h * 3))
    for i in range(3):
        for j in range(3):
            big.paste(img, (i * w, j * h))
    small = big.resize((side * 3, side * 3), Image.Resampling.LANCZOS).crop((side, side, 2 * side, 2 * side))
    # Keep the fine structure: the field's own broad patches come from floor_variation.
    a = np.asarray(small, dtype=np.float32)
    low = np.asarray(wrap_blur(small, hp * side / SIZE), dtype=np.float32)
    d = np.tile(a - low, (reps, reps))
    lo, hi = np.percentile(d, 2), np.percentile(d, 98)
    return np.clip((d - lo) / max(hi - lo, 1e-3) * 255.0, 0, 255).astype(np.uint8)


def main() -> None:
    raw = Path(sys.argv[1])
    OUT.mkdir(parents=True, exist_ok=True)
    for name, (src, turns, reps, hp) in SOURCES.items():
        m = bake(raw, name, src, turns, reps, hp)
        (OUT / f"{name}.lum").write_bytes(m.tobytes())
        print(f"{name}: {src} -> {name}.lum ({m.size} bytes, mean {m.mean():.0f})")


if __name__ == "__main__":
    main()
