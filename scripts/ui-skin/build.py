#!/usr/bin/env python3
"""Ringer 3D UI skin: pixel art in the title's style, drawn by script (no image generator,
no downloaded art).

    python3 scripts/ui-skin/build.py [--out DIR] [--preview DIR]

The look comes from the "Ringer" wordmark: six flat marble hues (one per letter), chunky
shapes, a heavy ink outline and a hard ink drop shadow down-right. Every piece is drawn on a
coarse art grid with hard edges (no anti-aliasing) and blown up PX times with nearest
neighbour, so the pixels stay visible and crisp (the game samples the atlas nearest too):

    panels      cream paper, ink outline, a lit top edge, a darker lip, and the six-marble
                signature (one dot per title hue, the "g" dot dipping) in the corner
    buttons     neutral blocks the game tints per kind (the title hues): lit top row, lip,
                press drops the block onto its shadow
    widgets     tabs, slider, toggle, window nubs, cursor, focus brackets, controller glyphs
    font        a 5x7 pixel font with an ink outline and shadow (white, tinted by the game)
    logo        the wordmark itself redrawn in pixels from the title face, one hue per letter

Writes, to <out> (default rust/crates/ringer-game/assets/skin):

    atlas-<colourway>.png   RGBA, straight alpha
    skin_mask.png           8-bit coverage of each piece's body (no shadow): the hit test reads it
    skin.json               rects, 9-slice insets, face/focus insets, the font, colourways

`--preview DIR` also writes a contact sheet and a 1280x800 mock. Needs numpy and Pillow.
Deterministic: no randomness, no metadata.
"""
import argparse, hashlib, json, os

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, '..', '..'))
OUT_DEFAULT = os.path.join(REPO, 'rust', 'crates', 'ringer-game', 'assets', 'skin')
FONT_TTF = os.path.join(REPO, 'rust', 'crates', 'ringer-game', 'assets', 'fonts', 'BricolageGrotesque.ttf')

PX = 3                 # output pixels per art pixel
ATLAS_W = 1024         # atlas width (height grows to fit, power of two, <= 2048)
PAD = 3                # transparent gutter between pieces

# ---- palette (the title's; shared with src/screens/home.rs and src/ui/mod.rs) -------------------------------------


def hexc(h):
    h = h.lstrip('#')
    return np.array([int(h[i:i + 2], 16) / 255.0 for i in (0, 2, 4)], np.float32)


INK = hexc('17121f')
INK2 = hexc('2a2236')
CREAM = hexc('fff4df')
PAPER_LIP = hexc('e9d3ad')
PAPER_DOT = hexc('f3e2c2')
WHITE = np.array([1.0, 1.0, 1.0], np.float32)
# The wordmark's letters, in order: R i n g e r.
HUES = [hexc('ff5a2a'), hexc('ffd23f'), hexc('14c06c'), hexc('1a7cff'), hexc('8b5cff'), hexc('00d8ff')]
RED, SUN, GREEN, BLUE, PURPLE, CYAN = HUES
DANGER = hexc('ff3b5c')


def lite(c, t=0.42):
    return c + (WHITE - c) * t


def dark(c, t=0.32):
    return c + (INK - c) * t


def grey(v):
    return np.array([v, v, v], np.float32)


# One colourway: the game no longer switches palettes; text is ink on paper.
COLOURWAYS = [
    dict(name='ringer', lcd=INK, lcd_bg=CREAM, accent=RED, accent2=SUN, text=INK, text_dark=INK, led=GREEN, glass=INK2),
]

# ---- the art grid ------------------------------------------------------------------------------------------------


class Px:
    """An art-pixel canvas: hard-edged RGBA (no partial alpha) plus a body mask."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.rgba = np.zeros((h, w, 4), np.float32)
        self.body = np.zeros((h, w), bool)
        self.yy, self.xx = np.mgrid[0:h, 0:w]

    def put(self, mask, color, body=False):
        c = np.asarray(color, np.float32)
        self.rgba[mask, :3] = c
        self.rgba[mask, 3] = 1.0
        if body:
            self.body |= mask

    def result(self):
        rgba = np.repeat(np.repeat(self.rgba, PX, axis=0), PX, axis=1)
        body = np.repeat(np.repeat(self.body, PX, axis=0), PX, axis=1).astype(np.float32)
        return rgba, body


def rr(c, x0, y0, x1, y1, r=0):
    """Pixels of the box [x0, x1) x [y0, y1) with pixel-circle corners of radius r."""
    xs, ys = c.xx + 0.5, c.yy + 0.5
    inside = (xs >= x0) & (xs < x1) & (ys >= y0) & (ys < y1)
    if r <= 0:
        return inside
    cx = np.clip(xs, x0 + r, x1 - r)
    cy = np.clip(ys, y0 + r, y1 - r)
    return inside & (((xs - cx) ** 2 + (ys - cy) ** 2) <= r * r + 0.25)


def poly(c, pts):
    im = Image.new('L', (c.w, c.h), 0)
    ImageDraw.Draw(im).polygon([(float(x), float(y)) for x, y in pts], fill=255)
    return np.asarray(im) > 127


def shift(m, dx, dy):
    out = np.zeros_like(m)
    h, w = m.shape
    ys0, ys1 = max(0, dy), min(h, h + dy)
    xs0, xs1 = max(0, dx), min(w, w + dx)
    out[ys0:ys1, xs0:xs1] = m[ys0 - dy:ys1 - dy, xs0 - dx:xs1 - dx]
    return out


def grow(m, diag=False):
    g = m | shift(m, 1, 0) | shift(m, -1, 0) | shift(m, 0, 1) | shift(m, 0, -1)
    if diag:
        g |= shift(m, 1, 1) | shift(m, -1, 1) | shift(m, 1, -1) | shift(m, -1, -1)
    return g


def top_edge(m, n=1):
    """The first n rows of a shape (pixels with a gap above them within n)."""
    e = np.zeros_like(m)
    for k in range(1, n + 1):
        e |= m & ~shift(m, 0, k)
    return e


def bottom_edge(m, n=1):
    e = np.zeros_like(m)
    for k in range(1, n + 1):
        e |= m & ~shift(m, 0, -k)
    return e


def left_edge(m):
    return m & ~shift(m, 1, 0)


def checker(c, phase=0):
    return ((c.xx + c.yy + phase) % 2) == 0


def block(c, body, face, lip_rows=2, outline=True, shadow=(1, 2), hi=None, lip=None, sparkle=True, ring=None):
    """The house block: hard ink shadow, ink outline, a flat face, a lit top row and a darker
    lip. Returns the outline-included silhouette."""
    sil = grow(body) if outline else body
    if ring is not None:
        ring_m = grow(sil, True) & ~sil
        sil_r = sil | ring_m
    else:
        sil_r = sil
    if shadow:
        c.put(shift(sil_r, *shadow) & ~sil_r, INK)
    if ring is not None:
        c.put(ring_m, ring, body=True)
    if outline:
        c.put(sil & ~body, INK, body=True)
    c.put(body, face, body=True)
    if lip_rows:
        c.put(bottom_edge(body, lip_rows), lip if lip is not None else dark(face, 0.28))
    c.put(top_edge(body), hi if hi is not None else lite(face, 0.6))
    if sparkle:
        # A two-pixel glint just inside the top-left corner.
        ys, xs = np.nonzero(body & ~top_edge(body) & ~left_edge(body))
        if len(ys):
            k = np.lexsort((xs, ys))[0]
            y0, x0 = ys[k], xs[k]
            c.put((c.yy == y0) & (c.xx >= x0) & (c.xx < x0 + 2), WHITE)
    return sil


def marble_dots(c, x0, y0, size=4, gap=1, dip=1):
    """The signature: six marble dots in the title's hues, the fourth (the g) dipping."""
    for i, h in enumerate(HUES):
        x = x0 + i * (size + gap + 1)
        y = y0 + (dip if i == 3 else 0)
        d = rr(c, x, y, x + size, y + size, size / 2.0 - 0.01 if size > 2 else 0)
        c.put(grow(d) & ~d, INK)
        c.put(d, h)
        c.put((c.xx == x) & (c.yy == y) & d, lite(h, 0.7))


# ---- pieces ------------------------------------------------------------------------------------------------------
# Each builder returns (canvas, meta), meta in ART pixels: slice [l, t, r, b] (None = stretch whole), face
# [l, t, r, b] (the content and focus area inside the piece), min [w, h]. scale() turns them into output pixels.


def paper_panel(W, H, r=3, dots=True, texture=True):
    c = Px(W, H)
    body = rr(c, 1, 1, W - 3, H - 3, r)
    block(c, body, CREAM, lip_rows=2, shadow=(2, 2), hi=WHITE, lip=PAPER_LIP, sparkle=False)
    if texture:
        # A dithered dog-ear of darker paper in the bottom-right corner (inside the corner slice).
        tri = poly(c, [(W - 14, H - 5), (W - 4, H - 5), (W - 4, H - 15)]) & body & ~bottom_edge(body, 2)
        c.put(tri & checker(c), PAPER_DOT)
    if dots:
        marble_dots(c, 5, 4)
    return c, body


def frame_modal():
    W, H = 100, 70
    c, _ = paper_panel(W, H)
    return c, dict(slice=[46, 13, 18, 18], face=[5, 12, 6, 7], min=[86, 60])


def frame_pod():
    W, H = 72, 120
    c, body = paper_panel(W, H)
    # A purple spine down the left edge (uniform along the stretch).
    spine = body & (c.xx < 4)
    c.put(spine, PURPLE)
    c.put(spine & left_edge(body), lite(PURPLE))
    return c, dict(slice=[46, 13, 18, 18], face=[7, 12, 6, 7], min=[60, 86])


def frame_main():
    W, H = 134, 100
    c, body = paper_panel(W, H, r=4)
    # An ink header bar under the dots.
    bar = body & (c.yy >= 11) & (c.yy < 13) & (c.xx >= 4) & (c.xx < W - 7)
    c.put(bar, INK2)
    return c, dict(slice=[46, 15, 18, 18], face=[5, 15, 6, 7], min=[100, 74])


def title_plate():
    """An ink banner with notched ribbon tails; the game writes the title on it in the hues."""
    W, H = 94, 19
    c = Px(W, H)
    body = poly(c, [(4, 1), (W - 7, 1), (W - 3, 8), (W - 7, H - 4), (4, H - 4), (1, 8)])
    block(c, body, INK2, lip_rows=1, shadow=(1, 2), hi=hexc('3b3150'), lip=INK, sparkle=False)
    marble_dots(c, 4, 6, size=2, gap=0, dip=1)
    return c, dict(slice=[27, 7, 9, 8], face=[27, 3, 9, 5], min=[50, 19])


def lcd_strip():
    """A small paper tag: list cards, toasts, banners, readouts."""
    W, H = 80, 22
    c = Px(W, H)
    body = rr(c, 1, 1, W - 2, H - 3, 2)
    block(c, body, CREAM, lip_rows=2, shadow=(1, 2), hi=WHITE, lip=PAPER_LIP, sparkle=False)
    tick = body & (c.xx >= 3) & (c.xx < 5) & (c.yy >= 4) & (c.yy < H - 7)
    c.put(tick, SUN)
    return c, dict(slice=[7, 5, 5, 6], face=[7, 3, 4, 5], min=[30, 20])


BUTTON_W, BUTTON_H = 60, 20
B_FACE, B_HI, B_LIP = grey(0.86), WHITE, grey(0.6)


def button(state, glint=None):
    """A neutral block the game tints per kind (white face x tint = the hue)."""
    W, H = BUTTON_W, BUTTON_H
    c = Px(W, H)
    press = state == 'pressed'
    dis = state == 'disabled'
    y0 = 3 if press else 2
    body = rr(c, 2, y0, W - 3, H - 4 + (1 if press else 0), 3)
    face = grey(0.95) if state == 'hover' else (grey(0.7) if dis else B_FACE)
    ring = WHITE if state == 'focus' else None
    block(c, body, face, lip_rows=1 if press else 2, shadow=(1, 1) if press else (1, 2), hi=B_HI if not dis else grey(0.76),
          lip=B_LIP if not dis else grey(0.55), sparkle=not dis, ring=ring)
    if dis:
        c.put(body & checker(c) & ~top_edge(body) & ~bottom_edge(body, 2), grey(0.62))
    if state == 'hover':
        # Two sparkle pixels in the top-right corner.
        c.put(((c.xx == W - 8) & (c.yy == y0 + 2)) | ((c.xx == W - 7) & (c.yy == y0 + 3)), WHITE)
    if glint is not None:
        gx = -6 + glint * (W + 12)
        band = (np.abs((c.xx - gx) + (c.yy - H / 2) * 0.6) < 1.6) & body & ~bottom_edge(body, 2)
        c.put(band, WHITE)
    return c, dict(slice=[7, 6, 7, 8], face=[3, 3, 4, 5], min=[34, 20])


def tab(state):
    W, H = 50, 14
    c = Px(W, H)
    body = rr(c, 2, 2, W - 3, H - 3, 2)
    face = {'active': SUN, 'hover': WHITE}.get(state, CREAM)
    lip = dark(SUN, 0.25) if state == 'active' else PAPER_LIP
    block(c, body, face, lip_rows=1, shadow=(1, 1), hi=WHITE, lip=lip, sparkle=state == 'active', ring=SUN if state == 'focus' else None)
    return c, dict(slice=[6, 5, 6, 5], face=[3, 2, 4, 3], min=[30, 14])


def slider_track():
    W, H = 87, 11
    c = Px(W, H)
    body = rr(c, 1, 1, W - 2, H - 2, 2)
    c.put(shift(grow(body), 1, 1) & ~grow(body), INK)
    c.put(grow(body) & ~body, INK, body=True)
    c.put(body, INK2, body=True)
    c.put(top_edge(body), INK)
    return c, dict(slice=[5, 4, 5, 4], face=[3, 3, 3, 4], min=[20, 11])


def slider_fill():
    W, H = 14, 4
    c = Px(W, H)
    m = rr(c, 0, 0, W, H)
    c.put(m, GREEN, body=True)
    c.put(top_edge(m), lite(GREEN, 0.5))
    c.put(bottom_edge(m), dark(GREEN, 0.25))
    return c, dict(slice=[1, 1, 1, 1], face=[0, 0, 0, 0], min=[3, 2])


def slider_knob(state):
    W, H = 11, 15
    c = Px(W, H)
    press = state == 'pressed'
    body = rr(c, 2, 2 + (1 if press else 0), W - 3, H - 4 + (1 if press else 0), 1)
    block(c, body, WHITE if state == 'hover' else CREAM, lip_rows=1 if press else 2, shadow=(1, 1) if press else (1, 2), hi=WHITE,
          lip=PAPER_LIP, sparkle=False, ring=SUN if state == 'focus' else None)
    for k in range(3):
        c.put((c.xx >= 4) & (c.xx < W - 5) & (c.yy == 5 + k * 2 + (1 if press else 0)), INK2)
    return c, dict(slice=None, face=[1, 1, 2, 4], min=[11, 15])


def toggle(on):
    W, H = 29, 15
    c = Px(W, H)
    track = rr(c, 2, 2, W - 3, H - 4, 5)
    c.put(shift(grow(track), 1, 2) & ~grow(track), INK)
    c.put(grow(track) & ~track, INK, body=True)
    c.put(track, GREEN if on else INK2, body=True)
    c.put(top_edge(track), lite(GREEN, 0.5) if on else INK)
    kx = W - 13 if on else 3
    knob = rr(c, kx, 3, kx + 9, H - 5, 2)
    c.put(grow(knob) & ~knob, INK)
    c.put(knob, CREAM)
    c.put(top_edge(knob), WHITE)
    c.put(bottom_edge(knob), PAPER_LIP)
    if on:
        c.put((c.xx == 6) & (c.yy >= 5) & (c.yy < H - 7), WHITE)
    else:
        c.put(rr(c, W - 9, 5, W - 6, H - 7, 1.4) & ~rr(c, W - 8, 6, W - 7, H - 8), lite(INK2, 0.35))
    return c, dict(slice=None, face=[2, 2, 3, 4], min=[29, 15])


def nub(kind, state):
    W, H = 9, 9
    c = Px(W, H)
    press = state == 'pressed'
    body = rr(c, 1, 1 + (1 if press else 0), W - 2, H - 2 + (1 if press else 0), 1)
    base = RED if kind == 'close' else SUN
    if state == 'hover':
        base = lite(base, 0.25)
    block(c, body, base, lip_rows=1, shadow=None if press else (1, 1), sparkle=False, ring=WHITE if state == 'focus' else None)
    cy = 4 + (1 if press else 0)
    if kind == 'close':
        xm = ((c.xx - 3) == (c.yy - (cy - 1))) | ((c.xx - 3) == (cy + 1 - c.yy))
        c.put(xm & (c.xx >= 3) & (c.xx <= 5) & (c.yy >= cy - 1) & (c.yy <= cy + 1), WHITE)
    else:
        c.put((c.yy == cy) & (c.xx >= 3) & (c.xx <= 5), INK)
    return c, dict(slice=None, face=[1, 1, 2, 2], min=[9, 9])


ARROW = [
    '#.........',
    '##........',
    '#o#.......',
    '#oo#......',
    '#ooo#.....',
    '#oooo#....',
    '#ooooo#...',
    '#oooooo#..',
    '#ooo####..',
    '#o#o#.....',
    '##.#o#....',
    '....#o#...',
    '.....##...',
]


def cursor():
    W, H = 12, 15
    c = Px(W, H)
    ink = np.zeros((H, W), bool)
    fill = np.zeros((H, W), bool)
    for y, row in enumerate(ARROW):
        for x, v in enumerate(row):
            if v == '#':
                ink[y + 1, x + 1] = True
            elif v == 'o':
                fill[y + 1, x + 1] = True
    sil = ink | fill
    c.put(shift(sil, 1, 1) & ~sil, INK)
    c.put(ink, INK, body=True)
    c.put(fill, CREAM, body=True)
    c.put(fill & ~shift(fill, 0, 1), WHITE)
    return c, dict(slice=None, face=[0, 0, 0, 0], min=[12, 15], hotspot=[1, 1])


def focus_ring(frame):
    """Four SUN corner brackets with an ink outline; they pulse in and out one pixel."""
    W, H = 22, 22
    c = Px(W, H)
    k = [0, 1, 1, 0][frame]
    L = 6
    br = np.zeros((H, W), bool)
    for (cx, cy, sx, sy) in ((1 + k, 1 + k, 1, 1), (W - 2 - k, 1 + k, -1, 1), (1 + k, H - 2 - k, 1, -1), (W - 2 - k, H - 2 - k, -1, -1)):
        for i in range(L):
            for t in range(2):
                br[cy + sy * t, cx + sx * i] = True
                br[cy + sy * i, cx + sx * t] = True
    c.put(grow(br) & ~br, INK)
    c.put(br, SUN)
    c.put(br & ~shift(br, 0, 1), WHITE)
    return c, dict(slice=[8, 8, 8, 8], face=[2, 2, 2, 2], min=[16, 16])


# ---- 5x7 pixel font ------------------------------------------------------------------------------------------------
FONT5x7 = {
    ' ': ['.....'] * 7,
    '!': ['..#..', '..#..', '..#..', '..#..', '..#..', '.....', '..#..'],
    '"': ['.#.#.', '.#.#.', '.....', '.....', '.....', '.....', '.....'],
    '#': ['.#.#.', '.#.#.', '#####', '.#.#.', '#####', '.#.#.', '.#.#.'],
    '$': ['..#..', '.####', '#.#..', '.###.', '..#.#', '####.', '..#..'],
    '%': ['##...', '##..#', '...#.', '..#..', '.#...', '#..##', '...##'],
    '&': ['.##..', '#..#.', '#.#..', '.#...', '#.#.#', '#..#.', '.##.#'],
    "'": ['..#..', '..#..', '.....', '.....', '.....', '.....', '.....'],
    '(': ['...#.', '..#..', '.#...', '.#...', '.#...', '..#..', '...#.'],
    ')': ['.#...', '..#..', '...#.', '...#.', '...#.', '..#..', '.#...'],
    '*': ['.....', '..#..', '#.#.#', '.###.', '#.#.#', '..#..', '.....'],
    '+': ['.....', '..#..', '..#..', '#####', '..#..', '..#..', '.....'],
    ',': ['.....', '.....', '.....', '.....', '..##.', '..#..', '.#...'],
    '-': ['.....', '.....', '.....', '#####', '.....', '.....', '.....'],
    '.': ['.....', '.....', '.....', '.....', '.....', '.##..', '.##..'],
    '/': ['.....', '....#', '...#.', '..#..', '.#...', '#....', '.....'],
    '0': ['.###.', '#...#', '#..##', '#.#.#', '##..#', '#...#', '.###.'],
    '1': ['..#..', '.##..', '..#..', '..#..', '..#..', '..#..', '.###.'],
    '2': ['.###.', '#...#', '....#', '...#.', '..#..', '.#...', '#####'],
    '3': ['#####', '...#.', '..#..', '...#.', '....#', '#...#', '.###.'],
    '4': ['...#.', '..##.', '.#.#.', '#..#.', '#####', '...#.', '...#.'],
    '5': ['#####', '#....', '####.', '....#', '....#', '#...#', '.###.'],
    '6': ['..##.', '.#...', '#....', '####.', '#...#', '#...#', '.###.'],
    '7': ['#####', '....#', '...#.', '..#..', '.#...', '.#...', '.#...'],
    '8': ['.###.', '#...#', '#...#', '.###.', '#...#', '#...#', '.###.'],
    '9': ['.###.', '#...#', '#...#', '.####', '....#', '...#.', '.##..'],
    ':': ['.....', '.##..', '.##..', '.....', '.##..', '.##..', '.....'],
    ';': ['.....', '.##..', '.##..', '.....', '.##..', '..#..', '.#...'],
    '<': ['...#.', '..#..', '.#...', '#....', '.#...', '..#..', '...#.'],
    '=': ['.....', '.....', '#####', '.....', '#####', '.....', '.....'],
    '>': ['.#...', '..#..', '...#.', '....#', '...#.', '..#..', '.#...'],
    '?': ['.###.', '#...#', '....#', '...#.', '..#..', '.....', '..#..'],
    '@': ['.###.', '#...#', '....#', '.##.#', '#.#.#', '#.#.#', '.###.'],
    'A': ['.###.', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
    'B': ['####.', '#...#', '#...#', '####.', '#...#', '#...#', '####.'],
    'C': ['.###.', '#...#', '#....', '#....', '#....', '#...#', '.###.'],
    'D': ['###..', '#..#.', '#...#', '#...#', '#...#', '#..#.', '###..'],
    'E': ['#####', '#....', '#....', '####.', '#....', '#....', '#####'],
    'F': ['#####', '#....', '#....', '####.', '#....', '#....', '#....'],
    'G': ['.###.', '#...#', '#....', '#.###', '#...#', '#...#', '.####'],
    'H': ['#...#', '#...#', '#...#', '#####', '#...#', '#...#', '#...#'],
    'I': ['.###.', '..#..', '..#..', '..#..', '..#..', '..#..', '.###.'],
    'J': ['..###', '...#.', '...#.', '...#.', '...#.', '#..#.', '.##..'],
    'K': ['#...#', '#..#.', '#.#..', '##...', '#.#..', '#..#.', '#...#'],
    'L': ['#....', '#....', '#....', '#....', '#....', '#....', '#####'],
    'M': ['#...#', '##.##', '#.#.#', '#.#.#', '#...#', '#...#', '#...#'],
    'N': ['#...#', '#...#', '##..#', '#.#.#', '#..##', '#...#', '#...#'],
    'O': ['.###.', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
    'P': ['####.', '#...#', '#...#', '####.', '#....', '#....', '#....'],
    'Q': ['.###.', '#...#', '#...#', '#...#', '#.#.#', '#..#.', '.##.#'],
    'R': ['####.', '#...#', '#...#', '####.', '#.#..', '#..#.', '#...#'],
    'S': ['.####', '#....', '#....', '.###.', '....#', '....#', '####.'],
    'T': ['#####', '..#..', '..#..', '..#..', '..#..', '..#..', '..#..'],
    'U': ['#...#', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
    'V': ['#...#', '#...#', '#...#', '#...#', '#...#', '.#.#.', '..#..'],
    'W': ['#...#', '#...#', '#...#', '#.#.#', '#.#.#', '#.#.#', '.#.#.'],
    'X': ['#...#', '#...#', '.#.#.', '..#..', '.#.#.', '#...#', '#...#'],
    'Y': ['#...#', '#...#', '.#.#.', '..#..', '..#..', '..#..', '..#..'],
    'Z': ['#####', '....#', '...#.', '..#..', '.#...', '#....', '#####'],
    '[': ['.###.', '.#...', '.#...', '.#...', '.#...', '.#...', '.###.'],
    '\\': ['.....', '#....', '.#...', '..#..', '...#.', '....#', '.....'],
    ']': ['.###.', '...#.', '...#.', '...#.', '...#.', '...#.', '.###.'],
    '^': ['..#..', '.#.#.', '#...#', '.....', '.....', '.....', '.....'],
    '_': ['.....', '.....', '.....', '.....', '.....', '.....', '#####'],
}
FONT_FIRST, FONT_COUNT, FONT_COLS = 32, 64, 16
CELL = (8, 10)          # art pixels per glyph cell: 5x7 + outline + shadow


def glyph_mask(ch):
    m = np.zeros((CELL[1], CELL[0]), bool)
    for r, line in enumerate(FONT5x7.get(ch, FONT5x7[' '])):
        for k, v in enumerate(line):
            if v == '#':
                m[1 + r, 1 + k] = True
    return m


def pixel_font():
    """White glyphs with an ink outline and an ink shadow (the game tints the white)."""
    rows = FONT_COUNT // FONT_COLS
    W, H = CELL[0] * FONT_COLS, CELL[1] * rows
    c = Px(W, H)
    for i in range(FONT_COUNT):
        g = glyph_mask(chr(FONT_FIRST + i))
        gx, gy = (i % FONT_COLS) * CELL[0], (i // FONT_COLS) * CELL[1]
        sil = grow(g)
        m = np.zeros((H, W), bool)
        cell = (slice(gy, gy + CELL[1]), slice(gx, gx + CELL[0]))
        sh = np.zeros_like(m)
        sh[cell] = shift(sil, 1, 1) & ~sil
        c.put(sh, INK)
        m[cell] = sil & ~g
        c.put(m, INK, body=True)
        m = np.zeros((H, W), bool)
        m[cell] = g
        c.put(m, WHITE, body=True)
    return c, dict(slice=None, face=[0, 0, 0, 0], min=list(CELL))


# ---- controller glyphs (generic shapes, no platform logos or colour schemes) ---------------------------------------
GLYPHS = ['face_a', 'face_b', 'face_x', 'face_y', 'face_cross', 'face_circle', 'face_square', 'face_triangle',
          'lb', 'rb', 'lt', 'rt', 'dpad', 'dpad_up', 'dpad_down', 'dpad_left', 'dpad_right', 'stick_l', 'stick_r',
          'start', 'select']


def stamp(c, ch, x, y, color=INK):
    g = glyph_mask(ch)[1:8, 1:6]
    m = np.zeros((c.h, c.w), bool)
    m[y:y + 7, x:x + 5] = g
    c.put(m, color)


def pad_glyph(name):
    W, H = 16, 16
    c = Px(W, H)

    def cap(body, face=CREAM):
        block(c, body, face, lip_rows=1, shadow=(1, 1), hi=WHITE, lip=PAPER_LIP, sparkle=False)

    if name.startswith('face_'):
        body = rr(c, 1, 1, 14, 14, 6.5)
        cap(body)
        k = name[5:]
        if len(k) == 1:
            stamp(c, k.upper(), 5, 4)
        elif k == 'cross':
            c.put(((c.xx - c.yy == 0) | (c.xx + c.yy == 14)) & (c.xx >= 4) & (c.xx <= 10), INK)
        elif k == 'circle':
            ring = rr(c, 4, 4, 11, 11, 3.5) & ~rr(c, 5, 5, 10, 10, 2.5)
            c.put(ring, INK)
        elif k == 'square':
            c.put(rr(c, 4, 4, 11, 11) & ~rr(c, 5, 5, 10, 10), INK)
        elif k == 'triangle':
            tri = poly(c, [(7.5, 3.5), (11.5, 10.5), (3.5, 10.5)])
            c.put(tri & ~grow(~tri) | (tri & (c.yy == 10)), INK)
            c.put(tri & ~(tri & ~grow(~tri)) & ~(c.yy == 10), CREAM)
    elif name in ('lb', 'rb'):
        body = rr(c, 1, 4, 14, 12, 2)
        cap(body)
        stamp(c, 'L' if name == 'lb' else 'R', 3, 5)
        stamp(c, 'B', 8, 5)
    elif name in ('lt', 'rt'):
        body = rr(c, 2, 1, 13, 14, 3)
        cap(body)
        stamp(c, 'L' if name == 'lt' else 'R', 3, 4)
        stamp(c, 'T', 8, 4)
    elif name.startswith('dpad'):
        body = rr(c, 5, 1, 10, 14) | rr(c, 1, 5, 14, 10)
        cap(body, INK2)
        lit = {'dpad_up': (7, 3), 'dpad_down': (7, 11), 'dpad_left': (3, 7), 'dpad_right': (11, 7)}
        for k, (ax, ay) in lit.items():
            on = name == k
            c.put(rr(c, ax, ay, ax + 2, ay + 2), SUN if on else lite(INK2, 0.3))
    elif name.startswith('stick_'):
        body = rr(c, 1, 1, 14, 14, 6.5)
        cap(body, INK2)
        capm = rr(c, 4, 3, 11, 10, 3.5)
        c.put(grow(capm) & ~capm, INK)
        c.put(capm, CREAM)
        c.put(top_edge(capm), WHITE)
        stamp(c, name[-1].upper(), 5, 3)
    elif name in ('start', 'select'):
        body = rr(c, 1, 4, 14, 12, 3.5)
        cap(body)
        if name == 'start':
            for k in range(3):
                c.put((c.yy == 6 + k * 2) & (c.xx >= 5) & (c.xx <= 10), INK)
        else:
            c.put(rr(c, 5, 6, 9, 10) & ~rr(c, 6, 7, 8, 9), INK)
            c.put(rr(c, 7, 8, 11, 11), INK)
    return c, dict(slice=None, face=[1, 1, 2, 2], min=[16, 16])


def marble_icon():
    """A light marble (the game tints it per card): ink outline, a swirl band, a white glint and
    the hard ink shadow."""
    W, H = 18, 18
    c = Px(W, H)
    body = rr(c, 2, 2, 15, 15, 6.5)
    sil = grow(body)
    c.put(shift(sil, 1, 2) & ~sil, INK)
    c.put(sil & ~body, INK, body=True)
    c.put(body, grey(0.88), body=True)
    band = body & (np.abs((c.xx - 8.5) + (c.yy - 8.5) * 0.9) < 1.6)
    c.put(band, grey(0.62))
    c.put(body & (c.yy >= 12), grey(0.74))
    c.put(band & (c.yy >= 12), grey(0.55))
    c.put(((c.xx == 5) & (c.yy >= 5) & (c.yy <= 6)) | ((c.xx == 6) & (c.yy == 4)), WHITE)
    return c, dict(slice=None, face=[0, 0, 0, 0], min=[W, H])


# ---- the wordmark, redrawn in pixels -------------------------------------------------------------------------------
_font_cache = {}


def ttf(size, weight=800):
    key = (size, weight)
    if key not in _font_cache:
        f = ImageFont.truetype(FONT_TTF, size)
        try:
            vals = []
            for a in f.get_variation_axes():
                n = a['name'] if isinstance(a['name'], str) else a['name'].decode()
                vals.append(weight if n.lower().startswith('weight') else a.get('default', a['minimum']))
            f.set_variation_by_axes(vals)
        except Exception:
            pass
        _font_cache[key] = f
    return _font_cache[key]


LOGO_WORD = 'Ringer'
LOGO_SIZE = 44          # art-pixel em size of the title face


def logo():
    """The title, letter by letter in its six hues, rasterised hard from the title face at art
    resolution: a lit top row, a darker bottom row, the ink outline and the hard ink shadow."""
    f = ttf(LOGO_SIZE, 800)
    asc, desc = f.getmetrics()
    W = int(f.getlength(LOGO_WORD)) + 10
    H = asc + desc + 6
    c = Px(W, H)
    letters = []
    for i, ch in enumerate(LOGO_WORD):
        x = 3 + f.getlength(LOGO_WORD[:i])
        im = Image.new('L', (W, H), 0)
        ImageDraw.Draw(im).text((x, 2), ch, fill=255, font=f)
        letters.append(np.asarray(im) > 110)
    union = np.zeros((H, W), bool)
    for m in letters:
        union |= m
    sil = grow(union, True)
    c.put(shift(sil, 1, 2) & ~sil, INK)
    c.put(sil & ~union, INK, body=True)
    for m, h in zip(letters, HUES):
        c.put(m, h, body=True)
        c.put(top_edge(m, 2), lite(h, 0.45))
        c.put(bottom_edge(m, 2), dark(h, 0.22))
    return c, dict(slice=None, face=[0, 0, 0, 0], min=[W, H])


# ---- the set ------------------------------------------------------------------------------------------------------


def scale(meta):
    out = dict(meta)
    for k in ('slice', 'face', 'min', 'hotspot'):
        if out.get(k) is not None:
            out[k] = [v * PX for v in out[k]]
    return out


def pieces(cw):
    out = [('frame/main', frame_main()), ('frame/pod', frame_pod()), ('frame/modal', frame_modal()),
           ('title_plate', title_plate()), ('lcd', lcd_strip()), ('slider/track', slider_track()),
           ('slider/fill', slider_fill()), ('cursor', cursor()), ('font', pixel_font()), ('logo', logo()), ('icon/marble', marble_icon())]
    for s in ('idle', 'hover', 'pressed', 'disabled', 'focus'):
        out.append((f'button/{s}', button(s)))
    for i in range(6):
        out.append((f'button/glint{i}', button('hover', glint=(i + 0.5) / 6.0)))
    for s in ('idle', 'hover', 'pressed', 'focus'):
        out.append((f'slider/knob_{s}', slider_knob(s)))
    out.append(('toggle/off', toggle(False)))
    out.append(('toggle/on', toggle(True)))
    for s in ('idle', 'hover', 'active', 'focus'):
        out.append((f'tab/{s}', tab(s)))
    for k in ('close', 'min'):
        for s in ('idle', 'hover', 'pressed', 'focus'):
            out.append((f'nub/{k}_{s}', nub(k, s)))
    for f in range(4):
        out.append((f'focus/{f}', focus_ring(f)))
    for g in GLYPHS:
        out.append((f'pad/{g}', pad_glyph(g)))
    return [(n, c, scale(m)) for n, (c, m) in out]


def pack(sizes):
    """Shelf packing, tallest first then by name: deterministic. Returns {name: (x, y)}, height."""
    order = sorted(sizes, key=lambda n: (-sizes[n][1], -sizes[n][0], n))
    pos = {}
    x = y = PAD
    shelf = 0
    for n in order:
        w, h = sizes[n]
        if x + w + PAD > ATLAS_W:
            x = PAD
            y += shelf + PAD
            shelf = 0
        pos[n] = (x, y)
        x += w + PAD
        shelf = max(shelf, h)
    height = y + shelf + PAD
    p2 = 64
    while p2 < height:
        p2 *= 2
    assert p2 <= 2048, f'atlas too tall: {height}'
    return pos, p2


def to_u8(a):
    return (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)


def hexs(c):
    return '#' + ''.join(f'{int(round(float(v) * 255)):02x}' for v in c)


def build(out_dir, preview=None):
    os.makedirs(out_dir, exist_ok=True)
    manifest = dict(version=2, generator='scripts/ui-skin/build.py', supersample=1, pixel=PX, colourways=[], pieces={},
                    font=None, mask='skin_mask.png')
    layout = None
    mask_img = None
    atlases = {}
    for cw in COLOURWAYS:
        drawn = {n: (c.result(), meta) for n, c, meta in pieces(cw)}
        if layout is None:
            sizes = {n: (r[0].shape[1], r[0].shape[0]) for n, (r, _) in drawn.items()}
            layout = pack(sizes)
            for n, ((rgba, _), meta) in drawn.items():
                x, y = layout[0][n]
                e = dict(rect=[x, y, rgba.shape[1], rgba.shape[0]], slice=meta['slice'], face=meta['face'], min=meta['min'])
                if meta.get('hotspot') is not None:
                    e['hotspot'] = meta['hotspot']
                manifest['pieces'][n] = e
            manifest['font'] = dict(piece='font', first=FONT_FIRST, count=FONT_COUNT, cols=FONT_COLS,
                                    cell=[CELL[0] * PX, CELL[1] * PX], dots=[5, 7], pitch=PX)
        pos, height = layout
        atlas = np.zeros((height, ATLAS_W, 4), np.float32)
        mask = np.zeros((height, ATLAS_W), np.float32)
        for n, ((rgba, body), _) in drawn.items():
            x, y = pos[n]
            h, w = rgba.shape[:2]
            atlas[y:y + h, x:x + w] = rgba
            mask[y:y + h, x:x + w] = body
        fn = f"atlas-{cw['name']}.png"
        Image.fromarray(to_u8(atlas), 'RGBA').save(os.path.join(out_dir, fn), optimize=False, compress_level=9)
        atlases[cw['name']] = atlas
        if mask_img is None:
            mask_img = mask
        manifest['colourways'].append(dict(
            name=cw['name'], atlas=fn,
            lcd=hexs(cw['lcd']), lcd_bg=hexs(cw['lcd_bg']), accent=hexs(cw['accent']), accent2=hexs(cw['accent2']),
            text=hexs(cw['text']), text_dark=hexs(cw['text_dark']), led=hexs(cw['led']), glass=hexs(cw['glass'])))
    Image.fromarray(to_u8(mask_img), 'L').save(os.path.join(out_dir, 'skin_mask.png'), optimize=False, compress_level=9)
    manifest['atlas_size'] = [ATLAS_W, layout[1]]
    with open(os.path.join(out_dir, 'skin.json'), 'w', newline='\n') as f:
        json.dump(manifest, f, indent=1, sort_keys=True)
        f.write('\n')
    if preview:
        write_preview(preview, manifest, atlases)
    return manifest


# ---- preview (contact sheet and a 1280x800 mock, the game's 9-slice maths, nearest sampling) -------------------------


def piece_img(atlas, e):
    x, y, w, h = e['rect']
    return Image.fromarray(to_u8(atlas[y:y + h, x:x + w]), 'RGBA')


def nine(img, sl, W, H):
    """Bevy's slicer: corners 1:1 (scaled down only when the target is smaller), edges and centre stretched."""
    if sl is None:
        return img.resize((W, H), Image.NEAREST)
    w, h = img.size
    l, t, r, b = sl
    k = min(W / w, H / h, 1.0)
    L, T, R, B = [int(round(v * k)) for v in (l, t, r, b)]
    out = Image.new('RGBA', (W, H))
    xs = [(0, l, 0, L), (l, w - r, L, W - R), (w - r, w, W - R, W)]
    ys = [(0, t, 0, T), (t, h - b, T, H - B), (h - b, h, H - B, H)]
    for (sx0, sx1, dx0, dx1) in xs:
        for (sy0, sy1, dy0, dy1) in ys:
            if sx1 > sx0 and sy1 > sy0 and dx1 > dx0 and dy1 > dy0:
                out.paste(img.crop((sx0, sy0, sx1, sy1)).resize((dx1 - dx0, dy1 - dy0), Image.NEAREST), (dx0, dy0))
    return out


def tinted(img, hexcol):
    a = np.asarray(img, np.float32) / 255
    a[..., :3] *= hexc(hexcol)
    return Image.fromarray(to_u8(a), 'RGBA')


def font_text(atlas, man, s, scale, colors):
    """Pixel-font text, each letter tinted by the next colour (one colour = plain)."""
    f = man['font']
    fx, fy, _, _ = man['pieces']['font']['rect']
    cw_, ch_ = f['cell']
    adv = int(cw_ * scale * 0.85)
    out = Image.new('RGBA', (adv * len(s) + cw_, int(ch_ * scale)))
    k_col = 0
    for i, chr_ in enumerate(s.upper()):
        k = ord(chr_) - f['first']
        if not 0 <= k < f['count']:
            k = 0
        gx, gy = fx + (k % f['cols']) * cw_, fy + (k // f['cols']) * ch_
        g = Image.fromarray(to_u8(atlas[gy:gy + ch_, gx:gx + cw_]), 'RGBA').resize((int(cw_ * scale), int(ch_ * scale)), Image.NEAREST)
        col = colors[k_col % len(colors)]
        if chr_ != ' ':
            k_col += 1
        out.alpha_composite(tinted(g, col), (i * adv, 0))
    return out


def write_preview(d, man, atlases):
    os.makedirs(d, exist_ok=True)
    for name, atlas in atlases.items():
        sheet = Image.new('RGBA', (1600, 1300), (58, 46, 40, 255))
        x = y = 10
        rowh = 0
        for n, e in sorted(man['pieces'].items()):
            img = piece_img(atlas, e)
            variants = [img]
            if e['slice']:
                w, h = img.size
                variants.append(nine(img, e['slice'], int(w * 1.7), int(h * 1.3)))
            for v in variants:
                if x + v.size[0] > 1590:
                    x = 10
                    y += rowh + 10
                    rowh = 0
                sheet.alpha_composite(v, (x, y))
                x += v.size[0] + 10
                rowh = max(rowh, v.size[1])
        sheet.save(os.path.join(d, f'sheet-{name}.png'))
        mock(d, man, atlas, name)


HUE_HEX = ['#ff5a2a', '#ffd23f', '#14c06c', '#1a7cff', '#8b5cff', '#00d8ff']


def mock(d, man, atlas, name, backdrop=None):
    W, H = 1280, 800
    if backdrop and os.path.exists(backdrop):
        im = Image.open(backdrop).convert('RGBA').resize((W, H))
        im.alpha_composite(Image.new('RGBA', (W, H), (23, 18, 31, 70)))
    else:
        yy = np.mgrid[0:H, 0:W][0].astype(np.float32)
        bg = hexc('6b3f22') * (1 - yy[..., None] / H * 0.4)
        im = Image.fromarray(to_u8(np.dstack([bg, np.ones((H, W))])), 'RGBA')
    P = man['pieces']
    body_font = ImageFont.truetype(os.path.join(os.path.dirname(FONT_TTF), 'Manrope.ttf'), 20)

    def put(n, x, y, w=None, h=None, tint=None):
        img = piece_img(atlas, P[n])
        if w:
            img = nine(img, P[n]['slice'], w, h)
        if tint:
            img = tinted(img, tint)
        im.alpha_composite(img, (x, y))

    def title_text(s, x, y, size, fill=(255, 244, 223, 255)):
        dr = ImageDraw.Draw(im)
        dr.text((x + 2, y + 4), s, font=ttf(size), fill=(23, 18, 31, 255))
        dr.text((x, y), s, font=ttf(size), fill=fill)

    # The wordmark and a tagline.
    lg = piece_img(atlas, P['logo'])
    im.alpha_composite(lg, (70, 250))
    im.alpha_composite(font_text(atlas, man, 'KNUCKLE DOWN. KNOCK EM OUT.', 0.9, ['#fff4df']), (78, 250 + lg.size[1] + 10))
    # The home cards on paper tags, each with its letter-hue chip.
    cards = [('Tower', 'Eight rings. One Black Taw.'), ('Quick match', 'You against a bot, any field'),
             ('Play online', 'One on one with a friend'), ('Marble Mountain', 'Race the mountain'),
             ('Marbles', 'Bags, the Book, the shop'), ('Profile', 'Level, title, aura')]
    for i, (t, s) in enumerate(cards):
        y = 40 + i * 104
        put('lcd', 720, y, 500, 92)
        hx = HUE_HEX[i % 6]
        dot = Image.new('RGBA', (48, 48))
        put_m = piece_img(atlas, P['pad/face_a'])
        put_m = tinted(put_m.resize((48, 48), Image.NEAREST), hx)
        im.alpha_composite(put_m, (748, y + 20))
        dr = ImageDraw.Draw(im)
        dr.text((812, y + 14), t, font=ttf(30), fill=(23, 18, 31, 255))
        dr.text((812, y + 52), s, font=body_font, fill=(23, 18, 31, 210))
    # A level panel, top-left.
    put('frame/modal', 24, 20, 470, 150)
    dr = ImageDraw.Draw(im)
    dr.text((60, 64), 'Lv 1 · Rookie', font=ttf(26), fill=(23, 18, 31, 255))
    put('slider/track', 60, 100, 260, 33)
    put('slider/fill', 69, 109, 90, 12)
    put('button/idle', 340, 84, 130, 60, tint='#ffd23f')
    title_text('150', 380, 96, 26)
    # Buttons in the kinds' hues.
    for i, (lab, hx) in enumerate((('Play', '#ff5a2a'), ('Online', '#8b5cff'), ('Go!', '#14c06c'), ('Quit', '#ff3b5c'))):
        put('button/idle' if i != 1 else 'button/focus', 70 + i * 150, 640, 140, 60, tint=hx)
        title_text(lab, 70 + i * 150 + 30, 652, 26)
    put('title_plate', 70, 560, 330, 57)
    im.alpha_composite(font_text(atlas, man, 'SETTINGS', 1.1, HUE_HEX), (140, 572))
    put('toggle/on', 430, 565)
    put('toggle/off', 530, 565)
    for i, s in enumerate(('active', 'idle', 'hover')):
        put(f'tab/{s}', 70 + i * 160, 730, 150, 42)
    put('cursor', 300, 450)
    im.save(os.path.join(d, f"mock-{name}.png"))


def tree_hash(d):
    h = hashlib.sha256()
    for fn in sorted(os.listdir(d)):
        with open(os.path.join(d, fn), 'rb') as f:
            h.update(fn.encode())
            h.update(f.read())
    return h.hexdigest()


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', default=OUT_DEFAULT)
    ap.add_argument('--preview', default=None)
    ap.add_argument('--backdrop', default=None, help='a game screenshot to lay the mock over')
    a = ap.parse_args()
    if a.backdrop:
        _mock = mock
        mock = lambda d, man, atlas, name: _mock(d, man, atlas, name, a.backdrop)  # noqa: E731
    build(a.out, a.preview)
