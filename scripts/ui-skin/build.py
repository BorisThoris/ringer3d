#!/usr/bin/env python3
"""Ringer 3D UI skin, drawn by script (no image generator, no downloaded art).

    python3 scripts/ui-skin/build.py [--out DIR] [--preview DIR]

Draws the riced-out 2000s shell set (irregular chrome window frames with fins, notches,
screws, grilles and LEDs; gel buttons; an LCD bezel and a dot-matrix font; slider, toggle,
tab, window nubs, cursor, focus brackets and controller button glyphs) once per colourway,
packs them into one atlas per colourway (same layout for all of them) and writes:

    <out>/atlas-<colourway>.png   RGBA, straight alpha, colour bled into transparent texels
    <out>/skin_mask.png           8-bit coverage of each piece's body (no shadow or glow):
                                  the alpha-mask hit test reads it
    <out>/skin.json               rects, 9-slice insets, face/focus insets, the font, colourways

Default out: rust/crates/ringer-game/assets/skin. Every piece is drawn at SS x supersampling
from signed distance fields and box-filtered down. Deterministic: seeded noise, no metadata.
`--preview DIR` also writes a contact sheet (each piece stretched with the same 9-slice maths
the game uses) and a 1280x800 mock per colourway. Needs numpy and Pillow; run it in WSL.
"""
import argparse, hashlib, json, math, os

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, '..', '..'))
OUT_DEFAULT = os.path.join(REPO, 'rust', 'crates', 'ringer-game', 'assets', 'skin')
FONT_TTF = os.path.join(REPO, 'rust', 'crates', 'ringer-game', 'assets', 'fonts', 'BricolageGrotesque.ttf')

SS = 4                 # supersampling
ATLAS_W = 1024         # atlas width (height grows to fit, power of two, <= 2048)
PAD = 3                # transparent gutter between pieces (bled colour)
SHADOW = (5.0, 7.0)    # the hard drop shadow offset (px)
SHADOW_A = 0.55
ONLY = []

# ---- colourways --------------------------------------------------------------------------------------------------


def hexc(h):
    h = h.lstrip('#')
    return np.array([int(h[i:i + 2], 16) / 255.0 for i in (0, 2, 4)], np.float32)


COLOURWAYS = [
    dict(name='chrome-blue', metal=hexc('d8e6ff'), metal_lo=hexc('1a2440'), accent=hexc('1f7bff'), accent2=hexc('00e0ff'),
         glass=hexc('0b1834'), glass2=hexc('1d3b78'), lcd=hexc('8af6ff'), lcd_bg=hexc('031319'), led=hexc('34f0ff'),
         text=hexc('f2f8ff'), text_dark=hexc('0b1330'), carbon=False),
    dict(name='candy-orange', metal=hexc('ffe9cf'), metal_lo=hexc('3a1a08'), accent=hexc('ff5a00'), accent2=hexc('ffc400'),
         glass=hexc('2a0f06'), glass2=hexc('6a2208'), lcd=hexc('ffb43a'), lcd_bg=hexc('170900'), led=hexc('ff9a1a'),
         text=hexc('fff4e6'), text_dark=hexc('2a1004'), carbon=False),
    dict(name='carbon-lime', metal=hexc('a9b2ba'), metal_lo=hexc('0e1114'), accent=hexc('8cff00'), accent2=hexc('e8ff3a'),
         glass=hexc('0d1110'), glass2=hexc('1e2a20'), lcd=hexc('b8ff4a'), lcd_bg=hexc('061003'), led=hexc('a8ff1a'),
         text=hexc('efffe0'), text_dark=hexc('0c1404'), carbon=True),
]

WHITE = np.array([1.0, 1.0, 1.0], np.float32)
BLACK = np.array([0.0, 0.0, 0.0], np.float32)

# ---- canvas ------------------------------------------------------------------------------------------------------


class Canvas:
    """A piece canvas sampled at SS x (premultiplied inside). Coordinates are output pixels."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        ys, xs = np.mgrid[0:h * SS, 0:w * SS].astype(np.float32)
        self.x = (xs + 0.5) / SS
        self.y = (ys + 0.5) / SS
        self.rgb = np.zeros((h * SS, w * SS, 3), np.float32)
        self.a = np.zeros((h * SS, w * SS), np.float32)
        self.body = np.zeros((h * SS, w * SS), np.float32)

    def cov(self, d):
        return np.clip(0.5 - d * SS, 0.0, 1.0)

    def paint_cov(self, cov, color, body=False):
        color = np.asarray(color, np.float32)
        c = color[None, None, :] if color.ndim == 1 else color
        a = cov[..., None]
        self.rgb = c * a + self.rgb * (1.0 - a)
        self.a = cov + self.a * (1.0 - cov)
        if body:
            self.body = np.maximum(self.body, cov)

    def paint(self, d, color, alpha=1.0, body=False):
        self.paint_cov(self.cov(d) * alpha, color)
        if body:
            self.body = np.maximum(self.body, self.cov(d))

    def shadow(self, shape, alpha=SHADOW_A, off=SHADOW):
        self.paint(shape(self.x - off[0], self.y - off[1]), BLACK, alpha)

    def result(self):
        H, W = self.h, self.w
        rgb = self.rgb.reshape(H, SS, W, SS, 3).mean(axis=(1, 3))
        a = self.a.reshape(H, SS, W, SS).mean(axis=(1, 3))
        body = self.body.reshape(H, SS, W, SS).mean(axis=(1, 3))
        out = np.zeros((H, W, 4), np.float32)
        nz = a > 1e-5
        out[..., :3][nz] = rgb[nz] / a[nz][:, None]
        out[..., 3] = a
        return np.clip(out, 0, 1), np.clip(body, 0, 1)


# ---- signed distances (vectorised) -------------------------------------------------------------------------------


def rbox(x, y, cx, cy, hw, hh, r):
    qx = np.abs(x - cx) - hw + r
    qy = np.abs(y - cy) - hh + r
    return np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - r


def rect(x, y, x0, y0, x1, y1, r=0.0):
    return rbox(x, y, (x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2, (y1 - y0) / 2, r)


def circle(x, y, cx, cy, r):
    return np.hypot(x - cx, y - cy) - r


def segment(x, y, ax, ay, bx, by, r):
    pax, pay, bax, bay = x - ax, y - ay, bx - ax, by - ay
    h = np.clip((pax * bax + pay * bay) / (bax * bax + bay * bay), 0, 1)
    return np.hypot(pax - bax * h, pay - bay * h) - r


def poly(x, y, pts):
    """Signed distance to a simple polygon (negative inside)."""
    pts = [(float(a), float(b)) for a, b in pts]
    n = len(pts)
    d = (x - pts[0][0]) ** 2 + (y - pts[0][1]) ** 2
    s = np.ones_like(x)
    j = n - 1
    for i in range(n):
        vx, vy = pts[i]
        wx, wy = pts[j]
        ex, ey = wx - vx, wy - vy
        px, py = x - vx, y - vy
        h = np.clip((px * ex + py * ey) / (ex * ex + ey * ey), 0, 1)
        bx, by = px - ex * h, py - ey * h
        d = np.minimum(d, bx * bx + by * by)
        c1 = y >= vy
        c2 = y < wy
        c3 = ex * py > ey * px
        flip = (c1 & c2 & c3) | (~c1 & ~c2 & ~c3)
        s = np.where(flip, -s, s)
        j = i
    return s * np.sqrt(d)


def smin(a, b, k):
    h = np.clip(0.5 + 0.5 * (b - a) / k, 0, 1)
    return b * (1 - h) + a * h - k * h * (1 - h)


def mix(a, b, t):
    """Blend colours a -> b by t; a, b are rgb triples or (h, w, 3) arrays, t scalar or (h, w)."""
    a = np.asarray(a, np.float32)
    b = np.asarray(b, np.float32)
    t = np.asarray(t, np.float32)
    if t.ndim >= 1:
        t = t[..., None]
    return a * (1 - t) + b * t


def sstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


# ---- materials -----------------------------------------------------------------------------------------------------


def bevel_normal(d, width, height=1.0):
    """Normal of a rounded bevel along the inside of shape d (width px)."""
    gy, gx = np.gradient(d)
    gx, gy = gx * SS, gy * SS
    t = np.clip(-d / width, 0, 1)
    slope = np.cos(t * math.pi / 2) * height
    nx, ny = gx * slope, gy * slope
    ln = np.sqrt(nx * nx + ny * ny + 1.0)
    return nx / ln, ny / ln


# A studio sky over a dark horizon over warm ground: the Y2K chrome reflection.
ENV = [(-1.0, (1.0, 1.0, 1.0)), (-0.35, (0.86, 0.9, 0.98)), (-0.04, (0.55, 0.6, 0.72)), (0.0, (0.1, 0.11, 0.16)),
       (0.12, (0.26, 0.22, 0.22)), (0.55, (0.72, 0.68, 0.66)), (1.0, (0.96, 0.95, 0.94))]


def env(u):
    u = np.clip(u, -1, 1)
    out = np.zeros(u.shape + (3,), np.float32)
    for (u0, c0), (u1, c1) in zip(ENV, ENV[1:]):
        m = (u >= u0) & (u <= u1)
        t = ((u - u0) / (u1 - u0))[m]
        out[m] = np.array(c0, np.float32) * (1 - t[:, None]) + np.array(c1, np.float32) * t[:, None]
    return out


def noise_rows(c, seed, scale=0.06, length=24):
    """Brushed-metal streaks: horizontal noise, smoothed along x."""
    rng = np.random.default_rng(seed)
    n = rng.standard_normal((c.h * SS, c.w * SS)).astype(np.float32)
    k = length * SS
    cs = np.cumsum(np.pad(n, ((0, 0), (k, 0)), mode='wrap'), axis=1)
    sm = (cs[:, k:] - cs[:, :-k]) / k
    rowv = rng.standard_normal((c.h * SS, 1)).astype(np.float32) * 0.6
    return (sm * 2.0 + rowv) * scale


def chrome(c, d, cw, bevel=6.0, y0=None, y1=None, brushed=0.0, seed=1, tint=None, dark=0.0, irid=0.16):
    """Mirror chrome: the sky/horizon/ground reflection, bent by the bevel normal, with a
    pearl (iridescent) cast on the bevels in the colourway's accents."""
    nx, ny = bevel_normal(d, bevel, 1.6)
    y0 = 0 if y0 is None else y0
    y1 = c.h if y1 is None else y1
    v = (c.y - y0) / max(1.0, y1 - y0) * 2 - 1
    u = v * 0.55 + ny * 0.95 - nx * 0.15
    col = env(u)
    tint = cw['metal'] if tint is None else tint
    col = col * (0.35 + 0.65 * tint)
    if brushed:
        col = col + noise_rows(c, seed)[..., None] * brushed
    lam = np.clip(-nx * 0.5 - ny * 0.8, -1, 1)
    col = col + np.clip(lam, 0, 1)[..., None] ** 3 * 0.35 - np.clip(-lam, 0, 1)[..., None] * 0.25
    if irid:
        col = col + (cw['accent2'][None, None, :] * np.clip(nx, 0, 1)[..., None] + cw['accent'][None, None, :] * np.clip(ny, 0, 1)[..., None]) * irid
    if dark:
        col = mix(col, cw['metal_lo'], dark)
    return np.clip(col, 0, 1)


def gel(c, d, base, y0, y1, bevel=8.0, glow=0.55):
    """Candy gel: deep at the top, lit from inside at the bottom, a dark rim."""
    t = np.clip((c.y - y0) / max(1.0, y1 - y0), 0, 1)
    deep = base * 0.42
    lit = np.clip(base * 1.25 + 0.18, 0, 1)
    col = mix(deep, lit, (t ** 1.6) * (0.5 + glow))
    rim = np.clip(1 + d / bevel, 0, 1)
    col = mix(col, base * 0.25, rim ** 2 * 0.8)
    return np.clip(col, 0, 1)


def gloss(c, shape_d, y_top, y_mid, inset=3.0, strength=0.9):
    """The wet highlight: the shape shrunk, top half, white fading down."""
    d = np.maximum(shape_d + inset, c.y - y_mid)
    a = strength * (1 - sstep(y_top, y_mid, c.y)) ** 1.2 + 0.08
    return d, np.clip(a, 0, 1)


def carbon(c, base, scale=6.0):
    """2x2 twill weave."""
    u = np.floor((c.x + c.y) / scale)
    v = np.floor((c.x - c.y) / scale)
    phase = (u + v) % 2
    fx = ((c.x + c.y) / scale) % 1.0
    fy = ((c.x - c.y) / scale) % 1.0
    sheen = np.where(phase > 0, np.sin(fx * math.pi), np.sin(fy * math.pi)) * 0.5 + 0.5
    lo = base * 0.55
    hi = np.clip(base * 1.9 + 0.04, 0, 1)
    return mix(lo, hi, sheen * np.where(phase > 0, 0.9, 0.55))


def glass(c, cw, d, y0, y1):
    """The smoked translucent face (carbon weave in carbon-lime)."""
    t = np.clip((c.y - y0) / max(1.0, y1 - y0), 0, 1)
    if cw['carbon']:
        col = mix(carbon(c, cw['glass2'] * 0.9), cw['glass'], t * 0.35)
    else:
        col = mix(cw['glass2'], cw['glass'], t ** 0.7)
    rim = np.clip(1 + d / 10.0, 0, 1)
    return mix(col, BLACK, rim ** 2 * 0.6)


# ---- reusable details --------------------------------------------------------------------------------------------


def screw(c, cw, cx, cy, r=5.0, angle=0.6):
    d = circle(c.x, c.y, cx, cy, r)
    c.paint(circle(c.x, c.y, cx + 0.8, cy + 1.2, r + 0.6), BLACK, 0.45)
    c.paint(d, chrome(c, d, cw, bevel=r * 0.9, y0=cy - r, y1=cy + r))
    ca, sa = math.cos(angle), math.sin(angle)
    for (dx, dy) in ((ca, sa), (-sa, ca)):
        s = segment(c.x, c.y, cx - dx * r * 0.62, cy - dy * r * 0.62, cx + dx * r * 0.62, cy + dy * r * 0.62, r * 0.13)
        c.paint(s, BLACK, 0.75)


def led(c, cx, cy, col, r=3.2, on=True):
    if on:
        g = np.exp(-((c.x - cx) ** 2 + (c.y - cy) ** 2) / (2 * (r * 2.2) ** 2))
        c.paint_cov(np.clip(g * 0.65, 0, 1), np.clip(col * 1.2, 0, 1))
    c.paint(circle(c.x, c.y, cx, cy, r + 1.2), BLACK, 0.8)
    c.paint(circle(c.x, c.y, cx, cy, r), np.clip(col * (1.0 if on else 0.22), 0, 1))
    c.paint(circle(c.x, c.y, cx - r * 0.35, cy - r * 0.35, r * 0.38), WHITE, 0.85 if on else 0.35)


def grille(c, x0, y0, cols, rows, pitch, r, clip=None):
    d = np.full_like(c.x, 1e3)
    for j in range(rows):
        for i in range(cols):
            ox = (pitch / 2) if j % 2 else 0
            d = np.minimum(d, circle(c.x, c.y, x0 + i * pitch + ox, y0 + j * pitch * 0.87, r))
    if clip is not None:
        d = np.maximum(d, clip)
    c.paint(d - 0.8, WHITE, 0.25)
    c.paint(d, BLACK, 0.9)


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


def text_cov(c, s, x, y, size, anchor='mm', weight=800):
    """Coverage of a string in the house display face, drawn at SS x."""
    im = Image.new('L', (c.w * SS, c.h * SS), 0)
    ImageDraw.Draw(im).text((x * SS, y * SS), s, fill=255, font=ttf(int(size * SS), weight), anchor=anchor)
    return np.asarray(im, np.float32) / 255.0


def etched(c, s, x, y, size, anchor='lm'):
    cov = text_cov(c, s, x, y, size, anchor, 700)
    sh = np.roll(np.roll(cov, SS // 2, axis=0), SS // 2, axis=1)
    c.paint_cov(sh * 0.5, WHITE)
    c.paint_cov(cov * 0.8, BLACK)


def stripes(c, cw, clip, x0, n=3, w=5.0, gap=4.0, slope=1.0):
    """Racing stripes: diagonal bands in the accent colours, clipped to a shape."""
    cols = [cw['accent'], cw['accent2'], cw['accent']]
    for i in range(n):
        u = (c.x - x0 - i * (w + gap)) + c.y * slope
        c.paint(np.maximum(np.abs(u) - w / 2, clip), cols[i % len(cols)], 0.95)


def body_paint(c, cw, shape, bevel=9, y0=0, y1=None, brushed=0.5, seed=1, dark=0.0):
    """The hard ink outline and the chrome body (both count for the hit mask)."""
    c.paint(shape + 1.6, BLACK, 0.95, body=True)
    c.paint(shape + 0.4, chrome(c, shape, cw, bevel=bevel, y0=y0, y1=y1, brushed=brushed, seed=seed, dark=dark), body=True)


def pipe(c, cw, face, gap=6.5):
    """A glowing light pipe running round the rim, a fixed distance outside the face (uniform
    along every edge, so it stretches cleanly)."""
    d = np.abs(face - gap) - 0.9
    g = np.exp(-np.maximum(d, 0) ** 2 / 5.0)
    col = np.clip(cw['accent2'] * 1.1, 0, 1)
    c.paint_cov(np.clip(g * 0.55, 0, 1) * c.cov(face - gap - 3.5), col)
    c.paint(d, col, 0.9)
    c.paint(np.abs(face - gap) - 0.35, WHITE, 0.6)


def recess(c, cw, face, y0, y1):
    """A smoked-glass face sunk into the chrome, with an inverted lip."""
    lip = face - 2.5
    c.paint(lip, chrome(c, -lip - 3, cw, bevel=3, y0=c.h, y1=0, dark=0.35))
    c.paint(face, glass(c, cw, face, y0, y1))


# ---- the pieces --------------------------------------------------------------------------------------------------
# Each builder returns (canvas, meta). meta: slice [l, t, r, b] (None = stretch whole), face [l, t, r, b]
# (the content and focus area inside the piece), min [w, h] (smallest sensible size).


def frame_main(cw):
    """The main menu shell: a raised grille hood top-left, an LED ear on the left, a chamfer
    bottom-left, a swept fin with racing stripes bottom-right. All of it in the corner cells."""
    W, H = 400, 300

    def shape_at(X, Y):
        body = rect(X, Y, 14, 34, W - 22, H - 28, 22)
        hood = poly(X, Y, [(22, 6), (118, 6), (146, 36), (22, 36)]) - 6
        ear = rect(X, Y, 4, 46, 30, 92, 8)
        fin = poly(X, Y, [(W - 108, H - 40), (W - 4, H - 3), (W - 30, H - 62)]) - 3
        spoiler = poly(X, Y, [(W - 104, 36), (W - 44, 6), (W - 16, 6), (W - 34, 40)]) - 3
        chamfer = poly(X, Y, [(0, H - 64), (60, H), (0, H)])
        return np.maximum(smin(smin(smin(smin(body, hood, 6), ear, 5), fin, 6), spoiler, 6), -chamfer)
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = shape_at(x, y)
    c.shadow(shape_at)
    body_paint(c, cw, shape, 9, 0, H, 0.5, 11)
    face = rect(x, y, 30, 46, W - 36, H - 40, 12)
    pipe(c, cw, face)
    recess(c, cw, face, 46, H - 40)
    sp_in = poly(x, y, [(W - 90, 34), (W - 42, 11), (W - 26, 11), (W - 40, 36)])
    stripes(c, cw, sp_in, W - 60, 3, 3.5, 3.0, -0.0 + 0.9)
    led(c, W - 30, 22, cw['led'], 2.4, True)
    hood_in = poly(x, y, [(30, 13), (112, 13), (130, 30), (30, 30)])
    grille(c, 36, 17, 9, 2, 7.4, 2.1, clip=hood_in)
    led(c, 18, 58, cw['led'], 2.8, True)
    led(c, 18, 72, cw['accent2'], 2.8, True)
    led(c, 18, 86, cw['led'], 2.8, False)
    screw(c, cw, 38, H - 26, 4.6, 0.3)
    screw(c, cw, W - 40, 42, 4.6, 1.1)
    fin_in = poly(x, y, [(W - 96, H - 36), (W - 16, H - 9), (W - 36, H - 52)])
    stripes(c, cw, fin_in, W - 120, 3, 4.0, 3.0, 0.55)
    etched(c, 'R3D//SYS MK.II', 62, H - 18, 10.5, 'lm')
    sheen = np.maximum(face + 1, poly(x, y, [(30, 46), (120, 46), (30, 120)]))
    c.paint(sheen, WHITE, 0.10)
    return c, dict(slice=[166, 96, 118, 84], face=[34, 50, 40, 44], min=[300, 220])


def frame_pod(cw):
    """The side pod: an antenna fin, a rounded top, a spine with vents, a bite out of the
    right side and a sub-woofer grille bottom-right."""
    W, H = 220, 360

    def shape_at(X, Y):
        b = rect(X, Y, 18, 40, W - 16, H - 22, 18)
        t = rect(X, Y, 18, 40, W - 16, 120, 44)
        spine = rect(X, Y, 6, 70, 30, H - 60, 10)
        antenna = poly(X, Y, [(24, 44), (36, 4), (52, 4), (62, 44)]) - 3
        bite = circle(X, Y, W - 10, 92, 18)
        return np.maximum(smin(smin(np.minimum(np.maximum(b, -(Y - 80)), t), spine, 6), antenna, 6), -bite)
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = shape_at(x, y)
    c.shadow(shape_at)
    body_paint(c, cw, shape, 9, 0, H, 0.5, 21)
    face = np.maximum(rect(x, y, 40, 60, W - 30, H - 38, 14), -circle(x, y, W - 10, 92, 26))
    pipe(c, cw, face)
    recess(c, cw, face, 60, H - 38)
    for i in range(5):
        c.paint(segment(x, y, 12, H - 96 + i * 7, 24, H - 96 + i * 7, 1.5), BLACK, 0.85)
    led(c, 44, 12, cw['led'], 3.0, True)
    led(c, 18, 84, cw['accent2'], 2.6, True)
    led(c, 18, 98, cw['led'], 2.6, True)
    sub = circle(x, y, W - 48, H - 60, 24)
    c.paint(sub - 3, chrome(c, sub - 3, cw, bevel=4, y0=H - 90, y1=H - 30))
    c.paint(sub, cw['metal_lo'] * 0.5)
    grille(c, W - 70, H - 80, 6, 5, 7.6, 2.0, clip=sub + 1)
    hub = circle(x, y, W - 48, H - 60, 6)
    c.paint(hub, chrome(c, hub, cw, bevel=4, y0=H - 66, y1=H - 54))
    screw(c, cw, 70, 52, 4.2, 0.9)
    etched(c, 'POD-7', 46, H - 28, 9.0, 'lm')
    sheen = np.maximum(face + 1, poly(x, y, [(40, 60), (110, 60), (40, 140)]))
    c.paint(sheen, WHITE, 0.10)
    return c, dict(slice=[72, 122, 76, 100], face=[44, 66, 34, 42], min=[170, 260])


def frame_modal(cw):
    """The modal: chamfered top-left (racing stripes) and bottom-right, a nub socket ear
    top-right, a side tab with an LED on the left."""
    W, H = 360, 240

    def shape_at(X, Y):
        body = poly(X, Y, [(54, 30), (W - 22, 30), (W - 22, H - 66), (W - 64, H - 24), (14, H - 24), (14, 70)]) - 6
        ear = rect(X, Y, W - 84, 4, W - 22, 40, 10)
        tab = poly(X, Y, [(14, 66), (14, 104), (2, 96), (2, 74)]) - 2
        return smin(smin(body, ear, 7), tab, 4)
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = shape_at(x, y)
    c.shadow(shape_at)
    body_paint(c, cw, shape, 9, 0, H, 0.5, 31)
    face = poly(x, y, [(62, 48), (W - 40, 48), (W - 40, H - 72), (W - 72, H - 40), (32, H - 40), (32, 78)]) - 4
    pipe(c, cw, face)
    recess(c, cw, face, 48, H - 40)
    sock = rect(x, y, W - 78, 10, W - 28, 34, 8)
    c.paint(sock, cw['metal_lo'] * 0.6)
    c.paint(np.maximum(sock, -(sock + 2)), BLACK, 0.6)
    tri = poly(x, y, [(22, 74), (58, 36), (90, 36), (22, 104)])
    stripes(c, cw, np.maximum(tri, shape + 3), -10, 3, 5.0, 4.0, -1.0)
    screw(c, cw, W - 36, H - 52, 4.4, 0.2)
    screw(c, cw, 30, H - 34, 4.4, 1.3)
    led(c, 8, 85, cw['led'], 2.4, True)
    etched(c, 'ALERT UNIT', 46, H - 31, 8.5, 'lm')
    return c, dict(slice=[96, 110, 80, 74], face=[38, 54, 44, 44], min=[260, 190])


def title_plate(cw):
    W, H = 280, 56
    pts = [(22, 6), (W - 10, 6), (W - 26, H - 12), (6, H - 12)]
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = poly(x, y, pts) - 2
    c.shadow(lambda X, Y: poly(X, Y, pts) - 2, 0.5, (4, 5))
    body_paint(c, cw, shape, 7, 6, H - 12, 0.6, 41)
    inlay = poly(x, y, [(34, 13), (W - 24, 13), (W - 34, H - 19), (22, H - 19)])
    c.paint(inlay - 1.5, BLACK, 0.7)
    if cw['carbon']:
        c.paint(inlay, carbon(c, cw['glass2']))
    else:
        c.paint(inlay, gel(c, inlay, cw['accent'] * 0.55 + cw['glass'] * 0.45, 13, H - 19, 5, 0.3))
    gd, ga = gloss(c, inlay, 13, (13 + H - 19) / 2, 1.5, 0.45)
    c.paint_cov(c.cov(gd) * ga, WHITE)
    screw(c, cw, 22, (H - 6) / 2, 3.6, 0.4)
    screw(c, cw, W - 28, (H - 6) / 2, 3.6, 1.2)
    return c, dict(slice=[40, 22, 44, 22], face=[40, 12, 44, 18], min=[120, 56])


BUTTON_W, BUTTON_H = 180, 60


def button_shape(x, y, W=BUTTON_W, H=BUTTON_H):
    """A pill with its bottom-right corner clipped: just off-symmetric enough."""
    pill = rect(x, y, 8, 8, W - 12, H - 14, 20)
    cut = poly(x, y, [(W - 40, H), (W, H - 34), (W, H)])
    return np.maximum(pill, -cut)


def button(cw, state, glint=None):
    W, H = BUTTON_W, BUTTON_H
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = button_shape(x, y)
    press = state == 'pressed'
    dis = state == 'disabled'
    off = (1.4, 2.1) if press else (3.5, 4.9)
    c.shadow(button_shape, 0.5, off)
    if state in ('hover', 'focus'):
        halo = cw['accent2'] if state == 'hover' else cw['lcd']
        g = np.clip(1 - np.maximum(shape, 0) / (7.0 if state == 'hover' else 8.0), 0, 1) ** 2
        c.paint_cov(g * (0.55 if state == 'hover' else 0.85), halo)
    c.paint(shape + 1.6, BLACK, 0.95, body=True)
    tint = cw['metal'] if not dis else np.array([0.6, 0.6, 0.62], np.float32)
    c.paint(shape + 0.4, chrome(c, shape, cw, bevel=6, y0=8, y1=H - 14, tint=tint), body=True)
    if state == 'focus':
        c.paint(np.abs(shape + 2.2) - 1.3, np.clip(cw['lcd'] * 1.1, 0, 1), 0.95)
    inner = shape + 5.0
    base = cw['accent']
    if dis:
        base = np.array([0.36, 0.38, 0.42], np.float32)
    elif state == 'hover':
        base = np.clip(base * 1.12 + 0.06, 0, 1)
    elif press:
        base = base * 0.78
    y0, y1 = 13, H - 19
    body_col = gel(c, inner, base, y0, y1, 6, 0.35 if press else 0.6)
    if cw['carbon'] and not dis:
        body_col = mix(carbon(c, cw['glass2'] * 0.8), body_col, 0.55)
    c.paint(inner + 1.2, BLACK, 0.7)
    c.paint(inner, body_col)
    if press:
        top_sh = np.clip(1 - (y - y0) / 10.0, 0, 1) * c.cov(inner)
        c.paint_cov(top_sh * 0.45, BLACK)
    gd, ga = gloss(c, inner, y0, y0 + (y1 - y0) * (0.62 if press else 0.5), 2.5, 0.35 if dis else (0.6 if press else 0.9))
    c.paint_cov(c.cov(gd) * ga, WHITE)
    if not dis:
        cau = rect(x, y, 30, y1 - 7, W - 46, y1 - 3, 2)
        c.paint(np.maximum(cau, inner + 2), WHITE, 0.22)
    if glint is not None:
        gx = -30 + glint * (W + 60)
        u = (x - gx) + (y - H / 2) * 0.55
        band = np.exp(-(u / 7.0) ** 2) * 0.85 + np.exp(-((u + 16) / 3.0) ** 2) * 0.5
        c.paint_cov(np.clip(band, 0, 1) * c.cov(inner), WHITE)
    if not dis:
        c.paint(segment(x, y, W - 34, H - 18, W - 22, H - 28, 1.2), np.clip(cw['accent2'], 0, 1), 0.9)
    return c, dict(slice=[34, 26, 40, 30], face=[8, 8, 12, 14], min=[100, 60])


def lcd_bezel(cw):
    W, H = 260, 64
    pts = [(12, 4), (W - 6, 4), (W - 6, H - 22), (W - 18, H - 10), (6, H - 10), (6, 14)]
    c = Canvas(W, H)
    x, y = c.x, c.y
    outer = poly(x, y, pts) - 3
    c.shadow(lambda X, Y: poly(X, Y, pts) - 3, 0.5, (4, 5))
    body_paint(c, cw, outer, 6, 4, H - 10, 0.4, 51, 0.15)
    scr = rect(x, y, 16, 12, W - 16, H - 18, 4)
    c.paint(scr - 2, BLACK, 0.85)
    t = np.clip((y - 12) / (H - 30), 0, 1)
    c.paint(scr, mix(cw['lcd_bg'] * 1.6 + 0.01, cw['lcd_bg'], t))
    c.paint_cov(np.clip(1 - (y - 12) / 7.0, 0, 1) * c.cov(scr) * 0.6, BLACK)
    c.paint(np.maximum(scr + 1, poly(x, y, [(16, 12), (34, 12), (16, 32)])), WHITE, 0.12)
    led(c, W - 14, 9, cw['led'], 1.8, True)
    return c, dict(slice=[30, 24, 30, 26], face=[18, 14, 18, 20], min=[80, 64])


def slider_track(cw):
    W, H = 260, 34
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = rect(x, y, 6, 6, W - 8, H - 10, 9)
    c.shadow(lambda X, Y: rect(X, Y, 6, 6, W - 8, H - 10, 9), 0.5, (3, 4))
    body_paint(c, cw, shape, 5, 6, H - 10, 0.0, 61, 0.1)
    ch = rect(x, y, 13, 12, W - 15, H - 16, 3)
    c.paint(ch - 1, BLACK, 0.9)
    c.paint(ch, cw['lcd_bg'])
    return c, dict(slice=[22, 14, 22, 16], face=[13, 12, 15, 16], min=[60, 34])


def slider_fill(cw):
    W, H = 40, 10
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = rect(x, y, 0, 0, W, H, 2)
    c.paint(shape, mix(np.clip(cw['lcd'] * 1.15, 0, 1), cw['accent'], np.clip(y / H, 0, 1) * 0.8), body=True)
    c.paint(rect(x, y, 2, 1, W - 2, 3.2, 1), WHITE, 0.55)
    return c, dict(slice=[4, 3, 4, 3], face=[0, 0, 0, 0], min=[8, 6])


def slider_knob(cw, state):
    W, H = 34, 46
    pts = [(6, 4), (W - 10, 4), (W - 6, H / 2 - 4), (W - 10, H - 12), (6, H - 12), (3, H / 2 - 4)]
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = poly(x, y, pts) - 2
    c.shadow(lambda X, Y: poly(X, Y, pts) - 2, 0.55, (3, 4) if state != 'pressed' else (1, 2))
    if state in ('hover', 'focus'):
        g = np.clip(1 - np.maximum(shape, 0) / 6.0, 0, 1) ** 2
        c.paint_cov(g * 0.7, cw['accent2'] if state == 'hover' else cw['lcd'])
    body_paint(c, cw, shape, 5, 4, H - 12, 0.0, 71, 0.18 if state == 'pressed' else 0.0)
    for i in range(4):
        yy = 12 + i * 5
        c.paint(segment(x, y, 9, yy, W - 13, yy, 0.9), BLACK, 0.75)
        c.paint(segment(x, y, 9, yy + 1.4, W - 13, yy + 1.4, 0.6), WHITE, 0.5)
    led(c, (W - 4) / 2, H - 20, cw['led'], 2.2, state != 'idle')
    return c, dict(slice=None, face=[3, 4, 6, 12], min=[34, 46])


def toggle(cw, on):
    W, H = 88, 44
    c = Canvas(W, H)
    x, y = c.x, c.y
    housing = rect(x, y, 4, 4, W - 8, H - 10, 14)
    c.shadow(lambda X, Y: rect(X, Y, 4, 4, W - 8, H - 10, 14), 0.55, (4, 5))
    body_paint(c, cw, housing, 5, 4, H - 10, 0.0, 81, 0.1)
    well = rect(x, y, 10, 10, W - 14, H - 16, 9)
    c.paint(well - 1, BLACK, 0.9)
    c.paint(well, cw['lcd_bg'] * 1.3 if not on else np.clip(cw['accent'] * 0.55, 0, 1))
    if on:
        g = np.exp(-((x - 24) ** 2) / 300.0) * c.cov(well)
        c.paint_cov(np.clip(g * 0.6, 0, 1), np.clip(cw['accent2'], 0, 1))
    kx = W - 32 if on else 26
    knob = rect(x, y, kx - 16, 7, kx + 12, H - 13, 8)
    c.paint(rect(x, y, kx - 15, 9, kx + 15, H - 10, 8), BLACK, 0.5)
    c.paint(knob + 1.2, BLACK, 0.9)
    c.paint(knob, chrome(c, knob, cw, bevel=5, y0=7, y1=H - 13))
    for i in range(3):
        xx = kx - 6 + i * 5
        c.paint(segment(x, y, xx, 14, xx, H - 20, 0.8), BLACK, 0.6)
    led(c, 24 if on else W - 30, (H - 6) / 2, cw['led'], 3.0, on)
    return c, dict(slice=None, face=[4, 4, 8, 10], min=[88, 44])


def tab(cw, state):
    W, H = 150, 42
    pts = [(20, 4), (W - 26, 4), (W - 6, H - 6), (4, H - 6)]
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = poly(x, y, pts) - 2
    active = state == 'active'
    c.shadow(lambda X, Y: poly(X, Y, pts) - 2, 0.45, (3, 3))
    if state in ('hover', 'focus'):
        g = np.clip(1 - np.maximum(shape, 0) / 6.0, 0, 1) ** 2
        c.paint_cov(g * 0.6, cw['accent2'] if state == 'hover' else cw['lcd'])
    body_paint(c, cw, shape, 5, 4, H - 6, 0.0, 91, 0.0 if active else 0.42)
    inner = poly(x, y, [(26, 10), (W - 30, 10), (W - 16, H - 9), (14, H - 9)])
    if active:
        c.paint(inner, gel(c, inner, cw['accent'], 10, H - 9, 4, 0.6))
        gd, ga = gloss(c, inner, 10, 21, 1.5, 0.75)
        c.paint_cov(c.cov(gd) * ga, WHITE)
        led(c, 30, H / 2 - 1, cw['led'], 2.0, True)
    else:
        c.paint(inner, mix(cw['glass2'], cw['glass'], np.clip((y - 10) / 24, 0, 1)) * (1.25 if state == 'hover' else 1.0))
    if state == 'focus':
        c.paint(np.abs(shape + 2.0) - 1.1, np.clip(cw['lcd'] * 1.1, 0, 1), 0.9)
    return c, dict(slice=[30, 14, 30, 12], face=[16, 6, 16, 8], min=[90, 42])


def nub(cw, kind, state):
    W, H = 28, 28
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = circle(x, y, 13, 13, 10)
    c.shadow(lambda X, Y: circle(X, Y, 13, 13, 10), 0.5, (2, 3) if state != 'pressed' else (1, 1))
    if state in ('hover', 'focus'):
        g = np.clip(1 - np.maximum(shape, 0) / 4.0, 0, 1) ** 2
        c.paint_cov(g * 0.8, cw['accent2'] if state == 'hover' else cw['lcd'])
    c.paint(shape + 1.4, BLACK, 0.95, body=True)
    c.paint(shape + 0.4, chrome(c, shape, cw, bevel=3, y0=3, y1=23), body=True)
    base = np.array([0.95, 0.16, 0.12], np.float32) if kind == 'close' else cw['accent']
    if state == 'pressed':
        base = base * 0.7
    elif state == 'hover':
        base = np.clip(base * 1.15 + 0.05, 0, 1)
    inner = circle(x, y, 13, 13, 7)
    c.paint(inner, gel(c, inner, base, 6, 20, 3, 0.6))
    gd, ga = gloss(c, inner, 6, 12, 1.0, 0.85)
    c.paint_cov(c.cov(gd) * ga, WHITE)
    if kind == 'close':
        g = np.minimum(segment(x, y, 10, 10, 16, 16, 1.1), segment(x, y, 16, 10, 10, 16, 1.1))
    else:
        g = segment(x, y, 9.5, 14, 16.5, 14, 1.2)
    c.paint(g, WHITE, 0.95)
    return c, dict(slice=None, face=[3, 3, 5, 5], min=[28, 28])


def cursor(cw):
    W, H = 32, 36
    pts = [(3, 2), (3, 25), (9, 19.5), (13.5, 30), (18, 28), (13.5, 18), (21, 17.5)]
    c = Canvas(W, H)
    x, y = c.x, c.y
    shape = poly(x, y, pts) - 0.6
    c.shadow(lambda X, Y: poly(X, Y, pts) - 0.6, 0.55, (3, 4))
    c.paint(shape + 1.5, BLACK, 1.0, body=True)
    c.paint(shape, chrome(c, shape, cw, bevel=3, y0=2, y1=30), body=True)
    c.paint(np.maximum(shape + 1.0, segment(x, y, 4.5, 5, 4.5, 21, 1.1)), np.clip(cw['accent2'], 0, 1), 0.9)
    return c, dict(slice=None, face=[0, 0, 0, 0], min=[32, 36], hotspot=[3, 2])


def focus_ring(cw, frame):
    """Focus brackets: four L brackets in the corners, a thin glow line along the edges (it
    stretches cleanly) and a spark that runs round each bracket, one position per frame."""
    W, H = 64, 64
    c = Canvas(W, H)
    x, y = c.x, c.y
    col = np.clip(cw['lcd'] * 1.15, 0, 1)
    edge = np.abs(rect(x, y, 6, 6, W - 6, H - 6, 10)) - 0.9
    g = np.exp(-np.maximum(edge, 0) ** 2 / 6.0)
    c.paint_cov(np.clip(g * 0.35, 0, 1), col)
    c.paint(edge, col, 0.55)
    L, T = 18.0, 2.4
    corners = ((4, 4, 1, 1), (W - 4, 4, -1, 1), (4, H - 4, 1, -1), (W - 4, H - 4, -1, -1))
    br = np.full_like(x, 1e3)
    for (cx, cy, sx, sy) in corners:
        br = np.minimum(br, segment(x, y, cx, cy, cx + sx * L, cy, T))
        br = np.minimum(br, segment(x, y, cx, cy, cx, cy + sy * L, T))
    c.paint(br - 1.4, BLACK, 0.7)
    c.paint(br, col)
    c.paint(br + 1.3, WHITE, 0.55)
    k = (frame / 4.0 * 2) % 2
    for (cx, cy, sx, sy) in corners:
        px, py = (cx + sx * L * (1 - k), cy) if k < 1 else (cx, cy + sy * L * (k - 1))
        c.paint_cov(np.clip(np.exp(-((x - px) ** 2 + (y - py) ** 2) / 8.0), 0, 1), WHITE)
    return c, dict(slice=[24, 24, 24, 24], face=[6, 6, 6, 6], min=[48, 48])


# ---- controller glyphs ----------------------------------------------------------------------------------------------
# Generic letters and shapes in the skin's own chrome-and-gel style: no platform logos or colour schemes.
GLYPHS = ['face_a', 'face_b', 'face_x', 'face_y', 'face_cross', 'face_circle', 'face_square', 'face_triangle',
          'lb', 'rb', 'lt', 'rt', 'dpad', 'dpad_up', 'dpad_down', 'dpad_left', 'dpad_right', 'stick_l', 'stick_r',
          'start', 'select']


def pad_glyph(cw, name):
    W, H = 48, 48
    c = Canvas(W, H)
    x, y = c.x, c.y
    ink = np.clip(cw['text'], 0, 1)
    acc = np.clip(cw['accent2'], 0, 1)

    def chrome_body(shape, y0, y1):
        c.shadow(shape, 0.5, (2.5, 3.5))
        d = shape(x, y)
        c.paint(d + 1.6, BLACK, 0.95, body=True)
        c.paint(d + 0.4, chrome(c, d, cw, bevel=4, y0=y0, y1=y1), body=True)
        inner = d + 3.5
        c.paint(inner, gel(c, inner, cw['glass2'] * 0.9 + cw['accent'] * 0.25, y0 + 3, y1 - 3, 4, 0.45))
        gd, ga = gloss(c, inner, y0 + 3, (y0 + y1) / 2, 1.5, 0.6)
        c.paint_cov(c.cov(gd) * ga, WHITE)

    def label(s, size, cx=23, cy=22.5):
        cov = text_cov(c, s, cx, cy, size, 'mm', 800)
        c.paint_cov(np.roll(np.roll(cov, SS, axis=0), SS // 2, axis=1) * 0.7, BLACK)
        c.paint_cov(cov, ink)

    def mark(d):
        c.paint(d - 1.2, BLACK, 0.6)
        c.paint(d, acc)

    if name.startswith('face_'):
        chrome_body(lambda X, Y: circle(X, Y, 23, 23, 19), 4, 42)
        k = name[5:]
        if len(k) == 1:
            label(k.upper(), 22)
        elif k == 'cross':
            mark(np.minimum(segment(x, y, 16, 16, 30, 30, 2.2), segment(x, y, 30, 16, 16, 30, 2.2)))
        elif k == 'circle':
            mark(np.abs(circle(x, y, 23, 23, 8)) - 2.2)
        elif k == 'square':
            mark(np.abs(rect(x, y, 16, 16, 30, 30, 1)) - 2.0)
        elif k == 'triangle':
            mark(np.abs(poly(x, y, [(23, 14), (32, 29), (14, 29)]) + 0.5) - 2.0)
    elif name in ('lb', 'rb'):
        # Bumpers: a slab with the outer top corner swept up.
        flip = name == 'rb'

        def bump(X, Y):
            Xf = (46 - X) if flip else X
            return smin(rect(Xf, Y, 4, 14, 42, 36, 8), poly(Xf, Y, [(6, 20), (14, 8), (30, 10), (30, 24)]) - 2, 5)
        chrome_body(bump, 8, 36)
        label(name.upper(), 15, 23, 25)
    elif name in ('lt', 'rt'):
        def trig(X, Y):
            return smin(poly(X, Y, [(12, 12), (34, 12), (39, 40), (7, 40)]) - 3, circle(X, Y, 23, 12, 12), 4)
        chrome_body(trig, 2, 42)
        label(name.upper(), 15, 23, 27)
    elif name.startswith('dpad'):
        def cross(X, Y):
            return np.minimum(rect(X, Y, 16, 4, 30, 42, 3), rect(X, Y, 4, 16, 42, 30, 3))
        d = cross(x, y)
        c.shadow(cross, 0.5, (2.5, 3.5))
        c.paint(d + 1.6, BLACK, 0.95, body=True)
        c.paint(d + 0.4, chrome(c, d, cw, bevel=4, y0=4, y1=42, dark=0.35), body=True)
        c.paint(circle(x, y, 23, 23, 4.5), BLACK, 0.35)
        arms = {'dpad_up': (23, 10, 0, -1), 'dpad_down': (23, 36, 0, 1), 'dpad_left': (10, 23, -1, 0), 'dpad_right': (36, 23, 1, 0)}
        for k, (ax, ay, dx, dy) in arms.items():
            lit = name == k
            tri = poly(x, y, [(ax + dx * 4, ay + dy * 4), (ax - dy * 4 - dx * 2, ay + dx * 4 - dy * 2), (ax + dy * 4 - dx * 2, ay - dx * 4 - dy * 2)])
            if lit:
                g = np.exp(-((x - ax) ** 2 + (y - ay) ** 2) / 50.0) * c.cov(d)
                c.paint_cov(np.clip(g, 0, 1) * 0.9, acc)
            c.paint(tri, acc if lit else BLACK, 1.0 if lit else 0.55)
    elif name.startswith('stick_'):
        d0 = circle(x, y, 23, 23, 20)
        c.shadow(lambda X, Y: circle(X, Y, 23, 23, 20), 0.5, (2.5, 3.5))
        c.paint(d0 + 1.6, BLACK, 0.95, body=True)
        c.paint(d0 + 0.4, chrome(c, d0, cw, bevel=4, y0=3, y1=43, dark=0.45), body=True)
        cap = circle(x, y, 23, 22, 13)
        c.paint(circle(x, y, 24, 25, 14), BLACK, 0.5)
        c.paint(cap, chrome(c, cap, cw, bevel=7, y0=9, y1=35))
        for r in (5.5, 9.5):
            c.paint(np.abs(circle(x, y, 23, 22, r)) - 0.6, BLACK, 0.35)
        label(name[-1].upper(), 14, 23, 22)
    elif name in ('start', 'select'):
        chrome_body(lambda X, Y: rect(X, Y, 5, 12, 41, 34, 11), 12, 34)
        if name == 'start':
            d = np.minimum(np.minimum(segment(x, y, 16, 17, 30, 17, 1.4), segment(x, y, 16, 22.5, 30, 22.5, 1.4)), segment(x, y, 16, 28, 30, 28, 1.4))
        else:
            d = np.minimum(np.abs(rect(x, y, 14.5, 16, 24.5, 26, 1)) - 1.0, rect(x, y, 20.5, 20, 30.5, 30, 1))
        c.paint(d - 1.0, BLACK, 0.6)
        c.paint(d, ink)
    return c, dict(slice=None, face=[2, 2, 4, 4], min=[48, 48])


# ---- dot-matrix LCD font ---------------------------------------------------------------------------------------------
# 5x7 cells for this skin. ASCII 32..95; the game upper-cases lowercase.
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
CELL_W, CELL_H, PITCH = 24, 32, 4      # 6x8 dot pitch (5x7 plus spacing), 4 px per dot


def lcd_font():
    """White dot-matrix glyphs (the game tints them): ghost dots, a glow, the lit dots."""
    rows = FONT_COUNT // FONT_COLS
    W, H = CELL_W * FONT_COLS, CELL_H * rows
    c = Canvas(W, H)
    x, y = c.x, c.y
    lx, ly = x % CELL_W, y % CELL_H
    col = np.floor(x / CELL_W).astype(int)
    row = np.floor(y / CELL_H).astype(int)
    dx = np.floor((lx - 2) / PITCH)
    dy = np.floor((ly - 2) / PITCH)
    ux = (lx - 2) - dx * PITCH - PITCH / 2 + 0.5
    uy = (ly - 2) - dy * PITCH - PITCH / 2 + 0.5
    inside = (dx >= 0) & (dx < 5) & (dy >= 0) & (dy < 7)
    dot = np.where(inside, rbox(ux, uy, 0, 0, 1.45, 1.45, 0.7), 1e3)
    lit = np.zeros((rows * 8, FONT_COLS * 6), bool)
    for i in range(FONT_COUNT):
        g = FONT5x7.get(chr(FONT_FIRST + i), FONT5x7[' '])
        for r, line in enumerate(g):
            for k, v in enumerate(line):
                if v == '#':
                    lit[(i // FONT_COLS) * 8 + r, (i % FONT_COLS) * 6 + k] = True
    li = np.clip(row * 8 + dy.astype(int), 0, rows * 8 - 1)
    lj = np.clip(col * 6 + dx.astype(int), 0, FONT_COLS * 6 - 1)
    on = lit[li, lj] & inside
    c.paint(dot, WHITE, 0.13)
    on_d = np.where(on, dot, 1e3)
    small = c.cov(on_d).reshape(H, SS, W, SS).mean(axis=(1, 3))
    glow = np.asarray(Image.fromarray((small * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(1.6)), np.float32) / 255.0
    glow = np.repeat(np.repeat(glow, SS, axis=0), SS, axis=1)
    c.paint_cov(np.clip(glow * 0.9, 0, 1), WHITE)
    c.paint(on_d, WHITE, 1.0, body=True)
    return c, dict(slice=None, face=[0, 0, 0, 0], min=[CELL_W, CELL_H])


# ---- the set ------------------------------------------------------------------------------------------------------


def pieces(cw):
    out = [('frame/main', frame_main(cw)), ('frame/pod', frame_pod(cw)), ('frame/modal', frame_modal(cw)),
           ('title_plate', title_plate(cw)), ('lcd', lcd_bezel(cw)), ('slider/track', slider_track(cw)),
           ('slider/fill', slider_fill(cw)), ('cursor', cursor(cw)), ('font', lcd_font())]
    for s in ('idle', 'hover', 'pressed', 'disabled', 'focus'):
        out.append((f'button/{s}', button(cw, s)))
    for i in range(6):
        out.append((f'button/glint{i}', button(cw, 'hover', glint=(i + 0.5) / 6.0)))
    for s in ('idle', 'hover', 'pressed', 'focus'):
        out.append((f'slider/knob_{s}', slider_knob(cw, s)))
    out.append(('toggle/off', toggle(cw, False)))
    out.append(('toggle/on', toggle(cw, True)))
    for s in ('idle', 'hover', 'active', 'focus'):
        out.append((f'tab/{s}', tab(cw, s)))
    for k in ('close', 'min'):
        for s in ('idle', 'hover', 'pressed', 'focus'):
            out.append((f'nub/{k}_{s}', nub(cw, k, s)))
    for f in range(4):
        out.append((f'focus/{f}', focus_ring(cw, f)))
    for g in GLYPHS:
        out.append((f'pad/{g}', pad_glyph(cw, g)))
    return out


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


def bleed(rgba):
    """Push colour into transparent texels so linear filtering has no dark fringe."""
    rgb = rgba[..., :3].copy()
    known = rgba[..., 3] > 0.004
    for _ in range(PAD + 1):
        w = known.astype(np.float32)
        acc = rgb * w[..., None]
        nacc, nw = acc.copy(), w.copy()
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            nacc += np.roll(np.roll(acc, dy, 0), dx, 1)
            nw += np.roll(np.roll(w, dy, 0), dx, 1)
        fill = (~known) & (nw > 0)
        rgb[fill] = nacc[fill] / nw[fill][:, None]
        known = known | fill
    out = rgba.copy()
    out[..., :3] = rgb
    return out


def to_u8(a):
    return (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)


def hexs(c):
    return '#' + ''.join(f'{int(round(float(v) * 255)):02x}' for v in c)


def build(out_dir, preview=None):
    os.makedirs(out_dir, exist_ok=True)
    manifest = dict(version=1, generator='scripts/ui-skin/build.py', supersample=SS, colourways=[], pieces={},
                    font=None, mask='skin_mask.png')
    layout = None
    mask_img = None
    atlases = {}
    for cw in [c for c in COLOURWAYS if not ONLY or c['name'] in ONLY]:
        drawn = {n: (c.result(), meta) for n, (c, meta) in pieces(cw)}
        if layout is None:
            sizes = {n: (r[0].shape[1], r[0].shape[0]) for n, (r, _) in drawn.items()}
            layout = pack(sizes)
            for n, ((rgba, _), meta) in drawn.items():
                x, y = layout[0][n]
                e = dict(rect=[x, y, rgba.shape[1], rgba.shape[0]], slice=meta['slice'], face=meta['face'], min=meta['min'])
                if 'hotspot' in meta:
                    e['hotspot'] = meta['hotspot']
                manifest['pieces'][n] = e
            manifest['font'] = dict(piece='font', first=FONT_FIRST, count=FONT_COUNT, cols=FONT_COLS, cell=[CELL_W, CELL_H],
                                    dots=[5, 7], pitch=PITCH)
        pos, height = layout
        atlas = np.zeros((height, ATLAS_W, 4), np.float32)
        mask = np.zeros((height, ATLAS_W), np.float32)
        for n, ((rgba, body), _) in drawn.items():
            x, y = pos[n]
            h, w = rgba.shape[:2]
            atlas[y:y + h, x:x + w] = rgba
            mask[y:y + h, x:x + w] = body
        atlas = bleed(atlas)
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


# ---- preview (contact sheet and a 1280x800 mock, same 9-slice maths as the game) -------------------------------------


def piece_img(atlas, e):
    x, y, w, h = e['rect']
    return Image.fromarray(to_u8(atlas[y:y + h, x:x + w]), 'RGBA')


def nine(img, sl, W, H):
    """Bevy's slicer: corners 1:1 (scaled down only when the target is smaller), edges and centre stretched."""
    if sl is None:
        return img.resize((W, H), Image.BILINEAR)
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
                out.paste(img.crop((sx0, sy0, sx1, sy1)).resize((dx1 - dx0, dy1 - dy0), Image.BILINEAR), (dx0, dy0))
    return out


def lcd_text(atlas, man, s, scale, color):
    f = man['font']
    fx, fy, _, _ = man['pieces']['font']['rect']
    cw_, ch_ = f['cell']
    out = Image.new('RGBA', (int(cw_ * scale * len(s)), int(ch_ * scale)))
    for i, chr_ in enumerate(s.upper()):
        k = ord(chr_) - f['first']
        if not 0 <= k < f['count']:
            k = 0
        gx, gy = fx + (k % f['cols']) * cw_, fy + (k // f['cols']) * ch_
        g = Image.fromarray(to_u8(atlas[gy:gy + ch_, gx:gx + cw_]), 'RGBA').resize((int(cw_ * scale), int(ch_ * scale)), Image.BILINEAR)
        arr = np.asarray(g, np.float32) / 255
        arr[..., :3] = arr[..., :3] * hexc(color)
        out.alpha_composite(Image.fromarray(to_u8(arr), 'RGBA'), (int(i * cw_ * scale), 0))
    return out


def write_preview(d, man, atlases):
    os.makedirs(d, exist_ok=True)
    for name, atlas in atlases.items():
        cwm = next(c for c in man['colourways'] if c['name'] == name)
        sheet = Image.new('RGBA', (1600, 1300), (40, 44, 52, 255))
        x = y = 10
        rowh = 0
        for n, e in sorted(man['pieces'].items()):
            img = piece_img(atlas, e)
            variants = [img]
            if e['slice']:
                w, h = img.size
                variants.append(nine(img, e['slice'], int(w * 1.7), int(h * 1.3)))
                variants.append(nine(img, e['slice'], max(e['min'][0], int(w * 0.8)), max(e['min'][1], int(h * 0.9))))
            for v in variants:
                if x + v.size[0] > 1590:
                    x = 10
                    y += rowh + 10
                    rowh = 0
                sheet.alpha_composite(v, (x, y))
                x += v.size[0] + 10
                rowh = max(rowh, v.size[1])
        sheet.save(os.path.join(d, f'sheet-{name}.png'))
        mock(d, man, atlas, cwm)


def mock(d, man, atlas, cwm):
    W, H = 1280, 800
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    bg = mix(hexc('101828'), hexc('2a3a5c'), (yy / H) ** 1.5)
    grid = ((xx % 32) < 1) | ((yy % 32) < 1)
    bg[grid] *= 1.35
    im = Image.fromarray(to_u8(np.dstack([bg, np.ones((H, W))])), 'RGBA')
    P = man['pieces']

    def put(n, x, y, w=None, h=None):
        e = P[n]
        img = piece_img(atlas, e)
        if w:
            img = nine(img, e['slice'], w, h)
        im.alpha_composite(img, (x, y))

    put('frame/main', 40, 60, 760, 560)
    put('title_plate', 70, 40, 360, 56)
    for i, s in enumerate(('idle', 'hover', 'pressed', 'disabled', 'focus')):
        put(f'button/{s}', 90, 130 + i * 70, 240, 60)
    put('button/glint2', 350, 130, 240, 60)
    put('lcd', 350, 210, 400, 64)
    im.alpha_composite(lcd_text(atlas, man, 'SCORE 004250', 0.75, cwm['lcd']), (374, 224))
    put('slider/track', 350, 300, 300, 34)
    put('slider/fill', 363, 312, 160, 10)
    put('slider/knob_idle', 506, 292)
    put('toggle/off', 350, 350)
    put('toggle/on', 450, 350)
    for i, s in enumerate(('active', 'idle', 'hover', 'focus')):
        put(f'tab/{s}', 350 + i * 100, 420, 110, 42)
    put('focus/0', 84, 404, 252, 72)
    put('frame/pod', 840, 60, 400, 400)
    for i, g in enumerate(GLYPHS):
        put(f'pad/{g}', 900 + (i % 6) * 52, 150 + (i // 6) * 54)
    put('frame/modal', 820, 480, 420, 280)
    for i, n in enumerate(('nub/min_idle', 'nub/close_hover')):
        put(n, 820 + 420 - 76 + i * 26, 488)
    put('cursor', 640, 520)
    im.save(os.path.join(d, f"mock-{cwm['name']}.png"))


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
    ap.add_argument('--only', default='', help='comma list of colourways (preview iteration only)')
    a = ap.parse_args()
    ONLY = [n for n in a.only.split(',') if n]
    build(a.out, a.preview)
    print('skin', a.out, tree_hash(a.out))
