"""Pixel-art drawing for the trailer: everything on one 480x270 grid, hard edges, a fixed ink and
palette (store-art.json's), all drawn by code. Canvases are numpy uint8 (H, W, 3); sprites RGBA."""
import json, math, os
import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

W, H = 480, 270
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
PAL = {k: tuple(int(v[i:i + 2], 16) for i in (1, 3, 5)) for k, v in
       json.load(open(os.path.join(REPO, 'scripts/store-art/store-art.json')))['palette'].items() if v.startswith('#')}
INK, CHALK, SUN = PAL['ink'], PAL['chalk'], PAL['sun']
RAINBOW = [PAL[k] for k in ('ember', 'sun', 'jade', 'tide', 'nova', 'volt')]
FONT = os.path.join(REPO, 'rust/crates/ringer-game/assets/fonts/BricolageGrotesque.ttf')
BAYER = (np.array([[0, 32, 8, 40, 2, 34, 10, 42], [48, 16, 56, 24, 50, 18, 58, 26], [12, 44, 4, 36, 14, 46, 6, 38],
                   [60, 28, 52, 20, 62, 30, 54, 22], [3, 35, 11, 43, 1, 33, 9, 41], [51, 19, 59, 27, 49, 17, 57, 25],
                   [15, 47, 7, 39, 13, 45, 5, 37], [63, 31, 55, 23, 61, 29, 53, 21]]) + 0.5) / 64
BAY = np.tile(BAYER, (H // 8 + 1, W // 8 + 1))[:H, :W]
YY, XX = np.mgrid[0:H, 0:W]


def mix(a, b, t):
    return tuple(int(round(x + (y - x) * t)) for x, y in zip(a, b))


def clamp(x, a=0.0, b=1.0):
    return max(a, min(b, x))


def out_back(p, s=1.9):
    p = clamp(p) - 1
    return p * p * ((s + 1) * p + s) + 1


def ease(p):
    p = clamp(p)
    return p * p * (3 - 2 * p)


# ---- sprites --------------------------------------------------------------------------------------
def blit(c, s, x, y):
    """Sprite `s` (RGBA, alpha is on or off) with its top left at x, y."""
    x, y = int(round(x)), int(round(y))
    h, w = s.shape[:2]
    x0, y0, x1, y1 = max(x, 0), max(y, 0), min(x + w, W), min(y + h, H)
    if x0 >= x1 or y0 >= y1:
        return c
    p = s[y0 - y:y1 - y, x0 - x:x1 - x]
    m = p[..., 3] > 127
    c[y0:y1, x0:x1][m] = p[..., :3][m]
    return c


def blit_c(c, s, cx, cy):
    return blit(c, s, cx - s.shape[1] / 2, cy - s.shape[0] / 2)


def scale(s, sx, sy=None):
    sy = sx if sy is None else sy
    w, h = max(1, int(round(s.shape[1] * sx))), max(1, int(round(s.shape[0] * sy)))
    return cv2.resize(s, (w, h), interpolation=cv2.INTER_NEAREST)


def grow(m, n):
    k = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * n + 1, 2 * n + 1))
    return cv2.dilate(m.astype(np.uint8), k) > 0


_fonts = {}


def font(size, wdth=85):
    if (size, wdth) not in _fonts:
        f = ImageFont.truetype(FONT, size)
        ax = [{'Weight': 800, 'Width': wdth, 'Optical Size': 96}.get(a['name'].decode() if isinstance(a['name'], bytes) else a['name'], a['default']) for a in f.get_variation_axes()]
        f.set_variation_by_axes(ax)
        _fonts[size, wdth] = f
    return _fonts[size, wdth]


def glyph_mask(ch, size):
    f = font(size)
    w = int(math.ceil(f.getlength(ch))) + 4
    im = Image.new('1', (w, int(size * 1.35)), 0)
    d = ImageDraw.Draw(im)
    d.fontmode = '1'
    d.text((2, 0), ch, font=f, fill=1)
    return np.array(im, bool), f.getlength(ch)


def dress(m, col, outline=2, drop=3):
    """A mask as arcade lettering: ink outline, hard ink drop, a light top band, a dithered dark foot."""
    pad = outline + drop + 1
    m = np.pad(m, pad)
    h, w = m.shape
    ys = np.where(m.any(1))[0]
    s = np.zeros((h, w, 4), np.uint8)
    body = grow(m, outline)
    shade = body.copy()
    for i in range(1, drop + 1):
        shade |= np.roll(body, (i, i), (0, 1))
    s[shade] = INK + (255,)
    if len(ys) == 0:
        return s, pad
    y0, y1 = ys[0], ys[-1] + 1
    v = (np.mgrid[0:h, 0:w][0] - y0) / max(1, y1 - y0)
    bay = np.tile(BAYER, (h // 8 + 1, w // 8 + 1))[:h, :w]
    lo, hi = mix(col, INK, 0.28), mix(col, (255, 255, 255), 0.45)
    s[m] = col + (255,)
    s[m & (v + (bay - .5) * .22 > .68)] = lo + (255,)
    s[m & ~np.roll(m, 1, 0)] = hi + (255,)           # lit top edges
    s[m & ~np.roll(m, 1, 0) & (v < .15)] = (255, 255, 255, 255)
    return s, pad


_words = {}


def letters(text, size, cols):
    """Per-letter sprites and their x: [(sprite, x, y)], total width."""
    key = (text, size, tuple(map(tuple, cols)))
    if key not in _words:
        out, x = [], 0.0
        for i, ch in enumerate(text):
            m, adv = glyph_mask(ch, size)
            if ch != ' ':
                s, pad = dress(m, tuple(cols[i % len(cols)]), 2 if size < 60 else 3, 2 if size < 40 else 4)
                out.append((s, x - pad - 2, -pad))
            x += adv - max(0, size // 40) + (size * .1 if ch == ' ' else 0)
        _words[key] = (out, x)
    return _words[key]


def slam(c, text, size, cx, cy, t, cols=(CHALK,), stagger=2, out_at=None):
    """Letters drop in one after another with a bounce; `t` in frames. `out_at`: they fall away."""
    ls, w = letters(text, size, cols)
    n = len(ls)
    for i, (s, x, y) in enumerate(ls):
        p = (t - i * stagger) / 11
        if p <= 0:
            continue
        dy = (1 - out_back(p)) * -90
        if p < .35:
            s = scale(s, 1, 1.35)
        if out_at is not None and t > out_at + i:
            k = t - out_at - i
            dy += k * k * .55 - k * 2.5
        blit(c, s, cx - w / 2 + x, cy - size * .62 + y + dy)
    return c


GLYPH5 = {k: v.split('/') for k, v in {
    'A': '.###./#...#/#...#/#####/#...#/#...#/#...#', 'B': '####./#...#/####./#...#/#...#/#...#/####.', 'C': '.###./#...#/#..../#..../#..../#...#/.###.',
    'D': '####./#...#/#...#/#...#/#...#/#...#/####.', 'E': '#####/#..../####./#..../#..../#..../#####', 'F': '#####/#..../####./#..../#..../#..../#....',
    'G': '.###./#...#/#..../#.###/#...#/#...#/.###.', 'H': '#...#/#...#/#####/#...#/#...#/#...#/#...#', 'I': '###/.#./.#./.#./.#./.#./###',
    'J': '..###/...#./...#./...#./...#./#..#./.##..', 'K': '#...#/#..#./###../#.#../#..#./#...#/#...#', 'L': '#..../#..../#..../#..../#..../#..../#####',
    'M': '#...#/##.##/#.#.#/#.#.#/#...#/#...#/#...#', 'N': '#...#/##..#/#.#.#/#..##/#...#/#...#/#...#', 'O': '.###./#...#/#...#/#...#/#...#/#...#/.###.',
    'P': '####./#...#/#...#/####./#..../#..../#....', 'Q': '.###./#...#/#...#/#...#/#.#.#/#..#./.##.#', 'R': '####./#...#/#...#/####./#.#../#..#./#...#',
    'S': '.####/#..../#..../.###./....#/....#/####.', 'T': '#####/..#../..#../..#../..#../..#../..#..', 'U': '#...#/#...#/#...#/#...#/#...#/#...#/.###.',
    'V': '#...#/#...#/#...#/#...#/#...#/.#.#./..#..', 'W': '#...#/#...#/#...#/#.#.#/#.#.#/##.##/#...#', 'X': '#...#/#...#/.#.#./..#../.#.#./#...#/#...#',
    'Y': '#...#/#...#/.#.#./..#../..#../..#../..#..', 'Z': '#####/....#/...#./..#../.#.../#..../#####', '0': '.###./#...#/#..##/#.#.#/##..#/#...#/.###.',
    '1': '.#./##./.#./.#./.#./.#./###', '2': '.###./#...#/....#/...#./..#../.#.../#####', '3': '####./....#/....#/.###./....#/....#/####.',
    '4': '...#./..##./.#.#./#..#./#####/...#./...#.', '5': '#####/#..../####./....#/....#/#...#/.###.', '6': '.###./#..../#..../####./#...#/#...#/.###.',
    '7': '#####/....#/...#./..#../..#../..#../..#..', '8': '.###./#...#/#...#/.###./#...#/#...#/.###.', '9': '.###./#...#/#...#/.####/....#/....#/.###.',
    '-': '..../..../..../####/..../..../....', '.': './././././#/#', ',': '../../../../../.#/#.', '!': '#/#/#/#/#/./#', "'": '#/#/./././././.'.replace('/./././././.', '/././././.'),
    '/': '....#/...#./...#./..#../.#.../.#.../#....', '+': '...../..#../..#../#####/..#../..#../.....', ' ': '.../.../.../.../.../.../...', '&': '.##../#..#./.##../.#.#./#..#./#..##/.##.#'}.items()}


def small(text, col=CHALK, k=1, outline=INK):
    rows = [[] for _ in range(7)]
    for ch in text:
        g = GLYPH5.get(ch, GLYPH5[' '])
        w = max(len(r) for r in g)
        for y in range(7):
            r = g[y] if y < len(g) else ''
            rows[y] += [v == '#' for v in r.ljust(w, '.')] + [False]
    m = np.kron(np.array(rows, bool), np.ones((k, k), bool))
    m = np.pad(m, 2)
    s = np.zeros(m.shape + (4,), np.uint8)
    if outline is not None:
        s[cv2.dilate(m.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0] = outline + (255,)
    s[m] = tuple(col) + (255,)
    return s


def panel(w, h, fill=CHALK, tab=None):
    """The game's own card: cream, ink edge, hard drop, clipped corners, a coloured tab."""
    s = np.zeros((h + 3, w + 3, 4), np.uint8)
    s[3:, 3:] = INK + (255,)
    s[:h, :w] = INK + (255,)
    s[2:h - 2, 2:w - 2] = fill + (255,)
    s[h - 4:h - 2, 2:w - 2] = mix(fill, INK, .18) + (255,)
    if tab:
        s[2:h - 2, 2:7] = tab + (255,)
    for y, x in ((0, 0), (0, w - 1), (h - 1, 0)):
        s[y, x] = 0
    s[3 + h - 1, w + 2] = 0
    return s


def plate(text, tab, k=1, extra=0):
    t = small(text, INK, k, None)
    p = panel(t.shape[1] + 14 + extra, t.shape[0] + 7, CHALK, tab)
    m = t[..., 3] > 0
    p[4:4 + t.shape[0], 10:10 + t.shape[1]][m] = t[m]
    return p


# ---- marbles --------------------------------------------------------------------------------------
_balls = {}


def ball(r, base, accent, angle=0.0, kind=0, steps=48):
    """A rolling glass marble: a cat's-eye or swirl inside, four dithered light steps, ink edge."""
    a = int(round(angle / (2 * math.pi) * steps)) % steps
    key = (r, tuple(base), tuple(accent), a, kind)
    if key in _balls:
        return _balls[key]
    n = 2 * r + 1
    y, x = np.mgrid[0:n, 0:n]
    u, v = (x - r) / r, (y - r) / r
    d2 = u * u + v * v
    z = np.sqrt(np.clip(1 - d2, 0, 1))
    th = a / steps * 2 * math.pi
    # Rolling to the right: turn about the axis into the screen, seen a little from above.
    qx, qy = u * math.cos(th) + v * math.sin(th), -u * math.sin(th) + v * math.cos(th)
    qz = z
    if kind == 0:
        pat = np.sin(3 * np.arctan2(qy, qx) + 3.2 * np.hypot(qx, qy)) > .45
    elif kind == 1:
        pat = (np.abs(qx + .25 * np.sin(4 * qy)) < .2) | (np.abs(qy) < .1)
    else:
        pat = np.sin(9 * (qx * .8 + qz * .6) + 2 * np.sin(5 * qy)) > .2
    light = np.clip(.18 + .95 * (-.45 * u - .62 * v + .64 * z), 0, 1.2)
    bay = np.tile(BAYER, (n // 8 + 1, n // 8 + 1))[:n, :n]
    lev = np.floor(light * 4 + (bay - .5) * .9).clip(0, 4).astype(int)
    s = np.zeros((n, n, 4), np.uint8)

    def ramp(c):
        return np.array([mix(c, INK, .62), mix(c, INK, .34), c, mix(c, (255, 255, 255), .22), mix(c, (255, 255, 255), .5)], np.uint8)
    s[..., :3] = np.where(pat[..., None], ramp(tuple(accent))[lev], ramp(tuple(base))[lev])
    # Light gathered at the far edge of the glass, and the window's highlight.
    rim = (d2 > .55) & (u * .5 + v * .8 > .62)
    if r < 100:
        s[rim] = mix(base, (255, 255, 255), .55) + (255,)
    hl = ((u + .36) / .2) ** 2 + ((v + .44) / .14) ** 2 < 1
    s[hl] = (255, 255, 255, 255)
    if r > 9:
        s[((u + .12) / .06) ** 2 + ((v + .62) / .05) ** 2 < 1] = (255, 255, 255, 255)
    s[..., 3] = np.where(d2 <= 1, 255, 0)
    edge = max(1.0, r * .075) / r
    s[(d2 <= 1) & (d2 > (1 - edge) ** 2)] = INK + (255,)
    _balls[key] = s
    return s


TEAM = [(PAL['ember'], SUN, 0), (PAL['tide'], CHALK, 0), (PAL['jade'], SUN, 1), (PAL['nova'], PAL['volt'], 2), (SUN, PAL['ember'], 1), (PAL['cherry'], CHALK, 0),
        (PAL['volt'], PAL['tide'], 2), (CHALK, PAL['cherry'], 0), (PAL['mint'], PAL['nova'], 1), ((40, 34, 66), PAL['nova'], 2), ((255, 140, 60), PAL['cherry'], 2), ((120, 200, 255), CHALK, 1), ((210, 60, 60), SUN, 1)]


def team(i, r, angle=0.0):
    b, a, k = TEAM[i % len(TEAM)]
    return ball(r, b, a, angle, k)


# ---- backgrounds and effects ----------------------------------------------------------------------
def dither(c1, c2, v):
    """c1 -> c2 by v (0..1 array) with ordered dithering."""
    c = np.empty((H, W, 3), np.uint8)
    c[:] = c1
    c[v > BAY] = c2
    return c


def rays(t, c1, c2, cx=W / 2, cy=H / 2, n=14, speed=.012):
    a = np.arctan2(YY - cy, XX - cx) + t * speed
    c = np.empty((H, W, 3), np.uint8)
    c[:] = c1
    c[(np.floor(a / (2 * math.pi) * n * 2) % 2) == 0] = c2
    d = np.hypot(XX - cx, YY - cy) / 300
    dark = (d * d) > BAY + .3
    c[dark] = (c[dark] * .72).astype(np.uint8)
    return c


def burst(c, x, y, t, col=SUN, big=1.0, seed=0):
    """A hit: star flash, shock ring, square sparks. `t` frames since the hit."""
    rng = np.random.RandomState(seed)
    if t < 0:
        return c
    if t < 7:
        a = np.arctan2(YY - y, XX - x)
        d = np.hypot(XX - x, YY - y)
        k = (1 - t / 9) * 42 * big
        star = d < k * (.42 + .58 * np.abs(np.cos(a * 4 + seed)) ** 6)
        star2 = d < k * .62 * (.42 + .58 * np.abs(np.cos(a * 4 + seed)) ** 6)
        c[grow(star, 2)] = INK
        c[star] = col
        c[star2] = (255, 255, 255)
    if t < 18:
        d = np.hypot(XX - x, YY - y)
        R = 10 + 66 * big * (1 - (1 - t / 18) ** 2)
        w = max(1.0, 5 * (1 - t / 18))
        ring = np.abs(d - R) < w
        c[ring & (BAY > t / 22)] = (255, 255, 255)
    for i in range(int(14 * big)):
        a, v = rng.uniform(0, 2 * math.pi), rng.uniform(1.4, 5.2) * big
        life = rng.randint(14, 30)
        if t >= life:
            continue
        px, py = x + math.cos(a) * v * t * (1 - t / 80), y + math.sin(a) * v * t * (1 - t / 80) + .09 * t * t
        s = 4 if t < life * .4 else 3 if t < life * .7 else 2
        cc = [(255, 255, 255), col, PAL['ember'], PAL['volt']][rng.randint(4)]
        x0, y0 = int(px) // 2 * 2, int(py) // 2 * 2
        c[max(0, y0 - 1):max(0, y0 + s + 1), max(0, x0 - 1):max(0, x0 + s + 1)] = INK
        c[max(0, y0):max(0, y0 + s), max(0, x0):max(0, x0 + s)] = cc
    return c


def shake(c, t, amp=4, seed=0):
    if t < 0 or t > 14:
        return c
    a = amp * (1 - t / 14)
    dx, dy = int(round(math.sin(t * 2.7 + seed) * a)), int(round(math.cos(t * 3.3 + seed) * a))
    return cv2.warpAffine(c, np.float32([[1, 0, dx], [0, 1, dy]]), (W, H), flags=cv2.INTER_NEAREST, borderMode=cv2.BORDER_REPLICATE)


def speed_lines(c, t, k=1.0, col=(255, 255, 255)):
    rng = np.random.RandomState(int(t) // 2)
    for _ in range(int(26 * k)):
        a = rng.uniform(0, 2 * math.pi)
        r0 = rng.uniform(150, 215)
        p0 = (int(W / 2 + math.cos(a) * r0 * 1.15), int(H / 2 + math.sin(a) * r0 * .72))
        p1 = (int(W / 2 + math.cos(a) * 330), int(H / 2 + math.sin(a) * 330 * .7))
        cv2.line(c, p0, p1, col, 1 + (rng.rand() < .3), cv2.LINE_4)
    return c


def mosaic(c, n):
    if n <= 1:
        return c
    s = cv2.resize(c, (math.ceil(W / n), math.ceil(H / n)), interpolation=cv2.INTER_AREA)
    return np.kron(s, np.ones((n, n, 1), np.uint8))[:H, :W].copy()


# ---- transitions: (A, B, p 0..1) -> canvas -------------------------------------------------------------
def tr_roll(A, B, p, i=0):
    """A marble taller than the screen rolls across; what is behind it is the next shot."""
    r = 160
    x = -r - 14 + (W + 2 * r + 28) * p
    c = np.where((XX < x)[..., None], B, A).copy()
    b, a, k = TEAM[i % len(TEAM)]
    return blit_c(c, ball(r, b, a, x / r, k, 160), x, H / 2)


def tr_mosaic(A, B, p, i=0):
    s = [4, 8, 16, 32, 32, 16, 8, 4][min(7, int(p * 8))]
    return mosaic(A if p < .5 else B, s)


def tr_tiles(A, B, p, i=0):
    """30 px tiles turn over in a diagonal wave."""
    c = np.empty_like(A)
    c[:] = INK
    T = 30
    for y in range(0, H, T):
        for x in range(0, W, T):
            q = clamp((p * 1.9 - (x / W * .55 + y / H * .35)) / 1.0)
            w = abs(math.cos(q * math.pi))
            src = A if q < .5 else B
            n = int(round(T * w))
            if n < 1:
                continue
            t = cv2.resize(src[y:y + T, x:x + T], (n, T), interpolation=cv2.INTER_NEAREST)
            o = (T - n) // 2
            c[y:y + T, x + o:x + o + n] = t
    return c


def tr_shutter(A, B, p, i=0):
    c = A.copy()
    for k in range(9):
        y0, y1 = k * 30, k * 30 + 30
        q = ease(clamp(p * 1.5 - k * .055))
        n = int(q * W)
        if n <= 0:
            continue
        if k % 2:
            c[y0:y1, :n] = B[y0:y1, W - n:]
            c[y0:y1, max(0, n - 4):n] = INK
        else:
            c[y0:y1, W - n:] = B[y0:y1, :n]
            c[y0:y1, W - n:W - n + 4] = INK
    return c


def tr_curtain(A, B, p, i=0):
    """An avalanche of marbles falls through the frame."""
    top = -200 + (H + 220) * p
    c = np.where((YY < top + 90)[..., None], B, A).copy()
    rng = np.random.RandomState(5 + i)
    for row in range(7):
        for k in range(-1, 11):
            x = k * 48 + (24 if row % 2 else 0) + rng.randint(-4, 5)
            y = top + row * 32 + rng.randint(-8, 9)
            blit_c(c, team(rng.randint(13), 28, y * .03 + k), x, y)
    return c


def tr_iris(A, B, p, i=0):
    """A ring closes on the old shot and opens on the new one, edged in ink and colour."""
    d = np.hypot(XX - W / 2, (YY - H / 2) * 1.05)
    q = abs(p * 2 - 1)
    r = 285 * q * q
    c = (A if p < .5 else B).copy()
    for w, col in ((0, RAINBOW[i % 6]), (9, CHALK), (15, INK)):
        c[d > r + w] = col
    return c


def tr_smash(A, B, p, i=0, x=W / 2, y=H / 2):
    """The old shot breaks into blocks that fly from the hit and fall."""
    t = p * 34
    c = B.copy()
    rng = np.random.RandomState(9 + i)
    T = 18
    for by in range(0, H, T):
        for bx in range(0, W, T):
            dx, dy = bx + T / 2 - x, by + T / 2 - y
            d = math.hypot(dx, dy) + 8
            dl = d * .016
            k = max(0.0, t - dl)
            v = 260 / (d + 40) + rng.uniform(1, 3)
            nx, ny = bx + dx / d * v * k + rng.uniform(-.6, .6) * k, by + dy / d * v * k - 2.4 * k + .3 * k * k
            s = max(3, int(T * (1 - k / 46)))
            blk = A[by:by + T, bx:bx + T]
            if k > 0:
                blk = cv2.resize(blk, (s, s), interpolation=cv2.INTER_NEAREST).copy()
                blk[[0, -1], :] = INK
                blk[:, [0, -1]] = INK
            x0, y0 = int(nx), int(ny)
            X0, Y0, X1, Y1 = max(0, x0), max(0, y0), min(W, x0 + blk.shape[1]), min(H, y0 + blk.shape[0])
            if X0 < X1 and Y0 < Y1:
                c[Y0:Y1, X0:X1] = blk[Y0 - y0:Y1 - y0, X0 - x0:X1 - x0]
    return c


def tr_checker(A, B, p, i=0):
    """Ordered-dither dissolve in 6 px cells with a hot edge."""
    cell = np.kron(BAYER, np.ones((6, 6)))
    th = np.tile(cell, (H // 48 + 1, W // 48 + 1))[:H, :W] * .5 + (XX / W + YY / H) * .25
    c = np.where((th < p)[..., None], B, A).copy()
    c[(th >= p) & (th < p + .06)] = RAINBOW[i % 6]
    return c


TRANS = {'roll': (tr_roll, 30), 'mosaic': (tr_mosaic, 16), 'tiles': (tr_tiles, 24), 'shutter': (tr_shutter, 20), 'curtain': (tr_curtain, 34), 'iris': (tr_iris, 24),
         'smash': (tr_smash, 40), 'checker': (tr_checker, 18)}


def wordmark(width):
    """The game's logo art brought down to the grid: hard alpha, few colours, clean ink edge."""
    im = Image.open(os.path.join(REPO, 'project-media/steam-art-v2/library_logo.png')).convert('RGBA')
    im = im.crop(im.getchannel('A').point(lambda v: 255 if v > 60 else 0).getbbox())
    h = round(im.height * width / im.width)
    a = np.asarray(im.resize((width, h), Image.LANCZOS)).copy()
    q = Image.fromarray(a[..., :3]).quantize(64, method=Image.Quantize.MAXCOVERAGE, dither=Image.Dither.NONE).convert('RGB')
    a[..., :3] = np.asarray(q)
    a[..., 3] = np.where(a[..., 3] > 127, 255, 0)
    return a


if __name__ == '__main__':
    import sys
    A = rays(0, PAL['tide'], PAL['nova'])
    B = rays(30, PAL['ember'], SUN)
    cells = []
    for n, (f, _) in TRANS.items():
        for p in (.25, .5, .75):
            cells.append(f(A, B, p, 1))
    c = rays(10, mix(PAL['nova'], INK, .3), mix(PAL['nova'], INK, .5))
    blit_c(c, wordmark(300), W / 2, 90)
    slam(c, "KNOCK 'EM OUT.", 40, W / 2, 190, 60, [CHALK])
    blit(c, plate('THE FROZEN LAKE', PAL['volt']), 12, 236)
    cells.append(c)
    c = dither(INK, mix(PAL['nova'], INK, .5), YY / H)
    for i in range(13):
        blit_c(c, team(i, 26, i), 40 + (i % 7) * 66, 50 + (i // 7) * 70)
    blit_c(c, ball(50, PAL['ember'], SUN, .4), 400, 200)
    burst(c, 120, 200, 4)
    burst(c, 250, 200, 12)
    cells.append(c)
    cells.append(slam(rays(3, PAL['jade'], PAL['mint']), 'MARBLE MOUNTAIN', 46, W / 2, H / 2, 16, RAINBOW))
    rows = [np.hstack(cells[i:i + 3]) for i in range(0, len(cells), 3)]
    Image.fromarray(np.vstack(rows)).save(sys.argv[1])
