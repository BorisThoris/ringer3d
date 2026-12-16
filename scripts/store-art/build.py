#!/usr/bin/env python3
"""Steam store art for Ringer 3D, drawn by script from real game renders (no image generator).

    python3 scripts/store-art/build.py {capsules|headers|badges|clips|sheet|verify|all}

Inputs and copy live in store-art.json beside this file; outputs go to project-media/steam-art-v2/.
Rules it follows (docs/steam/store-art.md): capsules carry the logo and no other legible text, the library hero
and page background carry none, and HUD is inpainted out of every render before it is used.
Needs Pillow + numpy; `clips` needs ffmpeg/ffprobe. Run it in WSL (python3).
"""
import glob, json, math, os, re, shutil, subprocess, sys, tempfile
import numpy as np
from PIL import Image, ImageDraw, ImageEnhance, ImageFilter, ImageFont, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, '..', '..'))
CFG = json.load(open(os.path.join(HERE, 'store-art.json'), encoding='utf-8'))
OUT = os.path.join(REPO, CFG['out'])
EXTRAS = os.path.join(OUT, 'extras')


def rp(p): return os.path.join(REPO, p)


def hexc(h, a=None):
    h = h.lstrip('#'); c = tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))
    return c + (a,) if a is not None else c


PAL = {k: hexc(v) for k, v in CFG['palette'].items() if not k.startswith('_')}
INK, CHALK = PAL['ink'], PAL['chalk']


def col(name): return PAL[name] if isinstance(name, str) and name in PAL else hexc(name)


def mix(a, b, t): return tuple(int(round(x + (y - x) * t)) for x, y in zip(a, b))


# ---- fonts ------------------------------------------------------------------------------------------------------
def _font_path(kind):
    name = CFG['fonts'][kind]
    dirs = ([os.environ['STORE_ART_FONTS']] if os.environ.get('STORE_ART_FONTS') else []) + CFG['fonts']['dirs'] + \
        [os.path.expanduser('~/.local/share/fonts'), '/usr/share/fonts/truetype', 'C:/Windows/Fonts']
    for d in dirs:
        hit = glob.glob(os.path.join(d, '**', name), recursive=True)
        if hit: return hit[0]
    sys.exit(f'font {name} not found; put it in $STORE_ART_FONTS or one of {dirs} (Google Fonts, OFL)')


_FC = {}


def font(kind, size, wght=800, wdth=100):
    """display = Bricolage Grotesque (variable: opsz, wght, wdth), ui = Manrope (wght), marker = Permanent Marker."""
    key = (kind, size, wght, wdth)
    if key in _FC: return _FC[key]
    f = ImageFont.truetype(_font_path(kind), size)
    try:
        axes = f.get_variation_axes(); vals = []
        for a in axes:
            n = a['name'] if isinstance(a['name'], str) else a['name'].decode()
            v = {'Weight': wght, 'Width': wdth, 'Optical size': min(96, max(12, size * 0.75))}.get(n, a['default'])
            vals.append(max(a['minimum'], min(a['maximum'], v)))
        f.set_variation_by_axes(vals)
    except OSError:
        pass  # a static font
    _FC[key] = f; return f


# ---- drawing helpers ------------------------------------------------------------------------------------------
def blur(im, r): return im.filter(ImageFilter.GaussianBlur(r)) if r > 0 else im


def shift(mask, dx, dy):
    out = Image.new('L', mask.size, 0); out.paste(mask, (int(round(dx)), int(round(dy)))); return out


def solid(size, c): return Image.new('RGBA', size, tuple(c[:3]) + (255,))


def paint(base, mask, c, alpha=255):
    """Composite colour c through mask onto base (RGBA)."""
    m = mask if alpha == 255 else mask.point(lambda v: v * alpha // 255)
    layer = Image.new('RGBA', base.size, tuple(c[:3]) + (0,)); layer.putalpha(m)
    return Image.alpha_composite(base, layer)


def marble(r, base, accent=None, outline=True, seed=0):
    """A toon marble: flat body, a swirl ribbon, a shade crescent, a hard highlight and an ink outline."""
    S = 4; R = r * S; pad = int(R * 0.14) + 2; n = 2 * (R + pad)
    img = Image.new('RGBA', (n, n), (0, 0, 0, 0)); c0 = (pad, pad, pad + 2 * R, pad + 2 * R)
    body = Image.new('L', (n, n), 0); ImageDraw.Draw(body).ellipse(c0, fill=255)
    img = paint(img, body, base)
    acc = accent or mix(base, CHALK, 0.55)
    rib = Image.new('L', (n, n), 0); d = ImageDraw.Draw(rib); ph = seed * 1.7
    for k, (amp, off, w) in enumerate([(0.38, -0.12, 0.2), (0.28, 0.32, 0.1)]):
        pts = [(pad + R + R * 1.1 * math.cos(t) * 1.0, pad + R + R * (off + amp * math.sin(2.2 * t + ph))) for t in np.linspace(-math.pi * 0.55, math.pi * 0.55, 40)]
        pts = [(pad + R + (x - pad - R) * 1.0, y) for x, y in pts]
        d.line(pts, fill=255, width=max(2, int(R * w)), joint='curve')
    rib = Image.fromarray(np.minimum(np.array(rib), np.array(body)))
    img = paint(img, rib, acc, 235)
    shade = Image.fromarray(np.maximum(0, np.array(body).astype(int) - np.array(shift(body, -R * 0.2, -R * 0.24)).astype(int)).astype(np.uint8))
    img = paint(img, blur(shade, R * 0.04), mix(base, INK, 0.55), 190)
    hi = Image.new('L', (n, n), 0); ImageDraw.Draw(hi).ellipse((pad + R * 0.42, pad + R * 0.34, pad + R * 0.98, pad + R * 0.74), fill=255)
    img = paint(img, hi, (255, 255, 255), 235)
    ImageDraw.Draw(hi).ellipse((pad + R * 1.36, pad + R * 1.38, pad + R * 1.56, pad + R * 1.56), fill=0)
    dot = Image.new('L', (n, n), 0); ImageDraw.Draw(dot).ellipse((pad + R * 1.3, pad + R * 1.36, pad + R * 1.48, pad + R * 1.52), fill=255)
    img = paint(img, dot, (255, 255, 255), 150)
    if outline:
        ring = Image.new('L', (n, n), 0); ImageDraw.Draw(ring).ellipse(c0, outline=255, width=max(2, int(R * 0.12)))
        img = paint(img, ring, INK)
    return img.resize((n // S, n // S), Image.LANCZOS)


# ---- the wordmark ---------------------------------------------------------------------------------------------
def _line_masks(letters, size):
    """Per-letter fill masks for one line, laid out with the font's own advances plus tracking."""
    W = CFG['wordmark']
    f = font('display', size, 800, W.get('width_axis', 100))
    text = ''.join(ch for ch, _ in letters)
    track = W.get('tracking', 0) * size
    use_dotless = W.get('marble_dot') and 'i' in text and f.getmask('\u0131').getbbox() is not None
    asc, desc = f.getmetrics()
    h = asc + desc; xs = []; x = 0.0
    for k, (ch, _) in enumerate(letters):
        xs.append(x); x += f.getlength(text[k:k + 2]) - f.getlength(text[k + 1:k + 2]) + track if k + 1 < len(text) else f.getlength(ch)
    w = int(x + size * 0.1)
    masks = []; stroke = int(size * 0.05); outer = Image.new('L', (w, h), 0)
    for (ch, c), x0 in zip(letters, xs):
        m = Image.new('L', (w, h), 0); g = '\u0131' if (ch == 'i' and use_dotless) else ch
        ImageDraw.Draw(m).text((x0, 0), g, font=f, fill=255); masks.append((m, col(c)))
        ImageDraw.Draw(outer).text((x0, 0), g, font=f, fill=255, stroke_width=stroke, stroke_fill=255)
    dot = None
    if use_dotless:
        k = text.index('i'); bi = f.getbbox('i'); bd = f.getbbox('\u0131')
        cx = xs[k] + (bd[0] + bd[2]) / 2
        cy = bi[1] + (bd[1] - bi[1]) * 0.42
        dot = (cx, cy, (bd[2] - bd[0]) * 0.86, col(letters[k][1]))
        ImageDraw.Draw(outer).ellipse((cx - dot[2] / 2 - stroke, cy - dot[2] / 2 - stroke, cx + dot[2] / 2 + stroke, cy + dot[2] / 2 + stroke), fill=255)
    return masks, (w, h), dot, outer


def wordmark(width, lines=1, scale_base=420):
    """'Ringer 3D' (or 'Ringer' over '3D'): marble-coloured letters, chalk-lit tops, ink outline and a toon
    extrusion, the i's dot a marble. Returns a tight RGBA image `width` wide."""
    W = CFG['wordmark']; S = scale_base
    letters = [tuple(x) for x in W['letters']]; suf = W['suffix']
    if lines == 1:
        rows = [letters + [(' ', 'chalk')] + [(ch, suf[1]) for ch in suf[0]]]
    else:
        rows = [letters, [(ch, suf[1]) for ch in suf[0]]]
    depth = int(S * 0.075); pad = depth + int(S * 0.16)
    rendered = []
    for i, row in enumerate(rows):
        size = S if (lines == 1 or i == 0) else int(S * 1.2)
        masks, (w, h), dot, om = _line_masks(row, size)
        cw, ch_ = w + 2 * pad, h + 2 * pad
        outer = Image.new('L', (cw, ch_), 0); outer.paste(om, (pad, pad))
        img = Image.new('RGBA', (cw, ch_), (0, 0, 0, 0))
        img = paint(img, blur(shift(outer, depth * 0.5, depth * 1.6), S * 0.05), (0, 0, 0), 130)   # soft cast shadow
        ext = Image.new('L', (cw, ch_), 0)
        for k in range(1, depth + 1): ext = Image.fromarray(np.maximum(np.array(ext), np.array(shift(outer, k * 0.3, k))))
        img = paint(img, ext, INK)                                                                  # toon extrusion
        img = paint(img, outer, INK)                                                                # ink outline
        for m, c in masks:
            mm = Image.new('L', (cw, ch_), 0); mm.paste(m, (pad, pad)); bb = mm.getbbox()
            if not bb: continue
            grad = Image.new('RGBA', (cw, ch_), (0, 0, 0, 0)); gd = ImageDraw.Draw(grad); y0, y1 = bb[1], bb[3]
            for y in range(y0, y1 + 1):                                                              # lit top, deep foot
                t = (y - y0) / max(1, y1 - y0)
                cc = mix(mix(c, (255, 255, 255), 0.42), c, t / 0.45) if t < 0.45 else mix(c, mix(c, INK, 0.3), (t - 0.45) / 0.55)
                gd.line((bb[0], y, bb[2], y), fill=cc + (255,))
            grad.putalpha(mm); img = Image.alpha_composite(img, grad)
            top = Image.fromarray(np.maximum(0, np.array(mm).astype(int) - np.array(shift(mm, 0, S * 0.022)).astype(int)).astype(np.uint8))
            ta = np.array(top); ta[int(y0 + (y1 - y0) * 0.5):, :] = 0; ta[:, :] = ta * 0.75
            img = paint(img, Image.fromarray(ta.astype(np.uint8)), (255, 255, 255), 255)           # rim light on the upper edges
        if dot:
            cx, cy, dr, dc = dot
            mb = marble(int(dr * 0.62), dc, mix(dc, CHALK, 0.7), outline=False, seed=3)
            img.alpha_composite(mb, (int(pad + cx - mb.width / 2), int(pad + cy - mb.height / 2)))
        rendered.append(img.crop(img.getbbox()))
    if len(rendered) == 1: im = rendered[0]
    else:
        gap = -int(S * 0.2); tw = max(r.width for r in rendered); th = sum(r.height for r in rendered) + gap
        im = Image.new('RGBA', (tw, th), (0, 0, 0, 0)); y = 0
        for r in rendered: im.alpha_composite(r, ((tw - r.width) // 2, y)); y += r.height + gap
    return im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)


# ---- inputs ---------------------------------------------------------------------------------------------------
def inpaint(im, rects):
    """Fill the HUD rects from their surroundings (normalised convolution, coarse to fine), then feather."""
    if not rects: return im
    a = np.asarray(im.convert('RGB')).astype(np.float32); H, Wd = a.shape[:2]
    sx, sy = Wd / 1920, H / 1080
    known = np.ones((H, Wd), np.float32)
    for x0, y0, x1, y1 in rects: known[int(y0 * sy):int(y1 * sy), int(x0 * sx):int(x1 * sx)] = 0
    hole = 1 - known; out = a.copy(); filled = known.copy()
    small = 8
    for rad in (6, 14, 30, 60, 120):
        # blur in a downscaled space for speed
        ws, hs = max(1, Wd // small), max(1, H // small)
        num = Image.fromarray(np.clip(out * filled[..., None], 0, 255).astype(np.uint8)).resize((ws, hs), Image.BILINEAR)
        den = Image.fromarray((filled * 255).astype(np.uint8)).resize((ws, hs), Image.BILINEAR)
        num = np.asarray(blur(num, rad / small)).astype(np.float32); den = np.asarray(blur(den, rad / small)).astype(np.float32) / 255
        fill = num / np.maximum(den, 1e-3)[..., None]
        fill = np.asarray(Image.fromarray(np.clip(fill, 0, 255).astype(np.uint8)).resize((Wd, H), Image.BICUBIC)).astype(np.float32)
        denf = np.asarray(Image.fromarray((den * 255).astype(np.uint8)).resize((Wd, H), Image.BILINEAR)).astype(np.float32) / 255
        sel = (filled == 0) & (denf > 0.15)
        out[sel] = fill[sel]; filled[sel] = 1
    if (filled == 0).any(): out[filled == 0] = a[known == 1].mean(axis=0)
    soft = np.asarray(blur(Image.fromarray((hole * 255).astype(np.uint8)), 6 * sx)).astype(np.float32)[..., None] / 255
    soft = np.maximum(soft, hole[..., None])
    res = a * (1 - soft) + out * soft
    # a little grain so the filled patch matches the render's texture
    rng = np.random.default_rng(7); res += (rng.normal(0, 2.2, res.shape) * soft)
    return Image.fromarray(np.clip(res, 0, 255).astype(np.uint8))


_SHOTS = {}


def shot(name):
    if name not in _SHOTS:
        s = CFG['shots'][name]
        im = Image.open(rp(s['file'])).convert('RGB')
        _SHOTS[name] = inpaint(im, CFG['hud_presets'].get(s.get('hud', 'none'), []))
    return _SHOTS[name]


def cover(img, w, h, focus=(0.5, 0.5)):
    s = max(w / img.width, h / img.height); im = img.resize((math.ceil(img.width * s), math.ceil(img.height * s)), Image.LANCZOS)
    x = int((im.width - w) * focus[0]); y = int((im.height - h) * focus[1]); return im.crop((x, y, x + w, y + h))


def vignette(img, strength=0.45, tint=INK):
    w, h = img.size; m = Image.new('L', (w, h), 0)
    ImageDraw.Draw(m).ellipse((-w * 0.15, -h * 0.2, w * 1.15, h * 1.2), fill=255)
    m = ImageOps.invert(blur(m, min(w, h) * 0.18))
    return paint(img.convert('RGBA'), m, tint, int(255 * strength))


def backdrop(spec, w, h):
    im = shot(spec['shot'])
    if spec.get('crop'): im = im.crop(tuple(spec['crop']))
    bg = cover(im, w, h, spec.get('focus', (0.5, 0.5)))
    bg = blur(bg, spec.get('blur', 0))
    bg = ImageEnhance.Color(bg).enhance(spec.get('sat', 1.12))
    bg = ImageEnhance.Brightness(bg).enhance(spec.get('dim', 0.8))
    return vignette(bg, spec.get('vignette', 0.5))


# ---- capsules -------------------------------------------------------------------------------------------------
def save(img, name, jpg=False):
    os.makedirs(OUT, exist_ok=True)
    p = os.path.join(OUT, name + ('.jpg' if jpg else '.png'))
    if jpg: img.convert('RGB').save(p, quality=94)
    else: img.save(p, optimize=True)
    return p


def capsule(name, spec):
    w, h = spec['size']
    if spec.get('icon'):
        ic = Image.open(rp(CFG['icon'])).convert('RGBA').resize((w, h), Image.LANCZOS)
        if spec.get('jpg'):
            bgc = Image.new('RGBA', (w, h), INK + (255,)); bgc.alpha_composite(ic); return save(bgc, name, True)
        return save(ic, name)
    if spec.get('transparent'):
        img = Image.new('RGBA', (w, h), (0, 0, 0, 0)); L = wordmark(int(w * spec['logo']), spec.get('lines', 1))
        img.alpha_composite(L, ((w - L.width) // 2, (h - L.height) // 2)); return save(img, name)
    img = backdrop(spec, w, h)
    if spec.get('text', True):
        L = wordmark(int(w * spec['logo']), spec.get('lines', 1))
        cy = int(h * spec['ly']); x0 = (w - L.width) // 2; y0 = cy - L.height // 2
        shade = Image.new('L', (w, h), 0); px, py = L.width * 0.1, L.height * 0.28
        ImageDraw.Draw(shade).ellipse((x0 - px, y0 - py, x0 + L.width + px, y0 + L.height + py), fill=255)
        img = paint(img, blur(shade, min(w, h) * 0.07), INK, spec.get('shade', 175))
        img.alpha_composite(L, (x0, y0))
    return save(img.convert('RGB'), name)


def cmd_capsules():
    for name, spec in CFG['capsules'].items():
        if name.startswith('_'): continue
        print('capsule', name, capsule(name, spec))


# ---- section headers and the badge strip -----------------------------------------------------------------------
def text_fit(d, txt, kind, size, maxw, wght=800, wdth=100):
    while size > 10:
        f = font(kind, size, wght, wdth)
        if d.textlength(txt, font=f) <= maxw: return f
        size -= 2
    return font(kind, size, wght, wdth)


def plate_base(W, H, box, c, radius=26, off=(7, 8)):
    img = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    sh = Image.new('L', (W, H), 0); ImageDraw.Draw(sh).rounded_rectangle(tuple(v + o for v, o in zip(box, off + off)), radius=radius, fill=255)
    img = paint(img, sh, INK)                                                  # toon offset block
    face = Image.new('L', (W, H), 0); ImageDraw.Draw(face).rounded_rectangle(box, radius=radius, fill=255)
    grad = Image.new('RGBA', (W, H)); gd = ImageDraw.Draw(grad)
    x0, y0, x1, y1 = box
    for x in range(W):                                                          # colour on the left fading into ink
        t = min(1, max(0, (x - x0) / (x1 - x0)))
        gd.line((x, 0, x, H), fill=mix(mix(c, INK, 0.5), mix(INK, (40, 30, 70), 0.6), min(1, t * 1.8) ** 0.8) + (255,))
    layer = grad.copy(); layer.putalpha(face); img = Image.alpha_composite(img, layer)
    stripes = Image.new('L', (W, H), 0); sd = ImageDraw.Draw(stripes)
    for k in range(-H, W, 22): sd.line((k, H, k + H, 0), fill=255, width=7)
    stripes = Image.fromarray(np.minimum(np.array(stripes), np.array(face)))
    img = paint(img, stripes, c, 14)
    gl = Image.new('L', (W, H), 0); ImageDraw.Draw(gl).rounded_rectangle((x0 + 14, y0 + 7, x1 - 14, y0 + 13), radius=3, fill=255)
    img = paint(img, gl, (255, 255, 255), 40)
    ol = Image.new('L', (W, H), 0); ImageDraw.Draw(ol).rounded_rectangle(box, radius=radius, outline=255, width=5)
    img = paint(img, ol, c)
    return img, face


def ink_text(img, xy, txt, f, fill, stroke=None, drop=None):
    d = ImageDraw.Draw(img); s = stroke if stroke is not None else max(2, int(f.size * 0.07))
    if drop: d.text((xy[0] + drop[0], xy[1] + drop[1]), txt, font=f, fill=INK + (255,), stroke_width=s, stroke_fill=INK + (255,))
    d.text(xy, txt, font=f, fill=tuple(fill[:3]) + (255,), stroke_width=s, stroke_fill=INK + (255,))


def header(sec, W=1100, H=150):
    c = col(sec['colour'])
    box = (8, 10, W - 16, H - 16)
    img, face = plate_base(W, H, box, c)
    # the ring motif on the right: an arc of chalk ring with marbles in it, clipped to the plate
    mot = Image.new('RGBA', (W, H), (0, 0, 0, 0)); md = ImageDraw.Draw(mot)
    cx, cy, rx, ry = W - 100, 78, 172, 70
    for a0 in range(0, 360, 14): md.arc((cx - rx, cy - ry, cx + rx, cy + ry), a0, a0 + 8, fill=CHALK + (150,), width=5)
    seeds = [(W - 210, 62, 15, 'ember'), (W - 172, 92, 13, 'volt'), (W - 132, 56, 16, 'sun'), (W - 92, 88, 14, 'nova'), (W - 60, 50, 12, 'jade')]
    for i, (mx, my, r, cc) in enumerate(seeds):
        mb = marble(r, col(cc), seed=i + int(sec['num'])); mot.alpha_composite(mb, (mx - mb.width // 2, my - mb.height // 2))
    clip = mot.getchannel('A'); clip = Image.fromarray(np.minimum(np.array(clip), np.array(face))); mot.putalpha(clip)
    img = Image.alpha_composite(img, mot)
    # the numbered marble on the left
    num_m = marble(50, c, mix(c, CHALK, 0.6), seed=int(sec['num']))
    img.alpha_composite(num_m, (24, (H - num_m.height) // 2 - 3))
    d = ImageDraw.Draw(img)
    fN = font('display', 50, 800, 85); tw = d.textlength(sec['num'], font=fN)
    ncx = 24 + num_m.width / 2; ncy = (H - num_m.height) / 2 - 3 + num_m.height / 2
    disc = Image.new('L', (W, H), 0); ImageDraw.Draw(disc).ellipse((ncx - 33, ncy - 33, ncx + 33, ncy + 33), fill=255)
    img = paint(img, disc, CHALK, 235)
    ring = Image.new('L', (W, H), 0); ImageDraw.Draw(ring).ellipse((ncx - 33, ncy - 33, ncx + 33, ncy + 33), outline=255, width=4)
    img = paint(img, ring, INK)
    d = ImageDraw.Draw(img); fb = d.textbbox((0, 0), sec['num'], font=fN)
    d.text((ncx - (fb[0] + fb[2]) / 2, ncy - (fb[1] + fb[3]) / 2), sec['num'], font=fN, fill=INK + (255,))
    # title and subtitle
    x = 158; maxw = W - 158 - 300
    fT = text_fit(d, sec['title'], 'display', 56, W - x - 270, 800, 85)
    ink_text(img, (x, 22), sec['title'], fT, CHALK, stroke=5, drop=(3, 5))
    fS = text_fit(d, sec['sub'], 'ui', 22, W - x - 285, 700)
    d = ImageDraw.Draw(img); d.text((x + 2, 96), sec['sub'], font=fS, fill=mix(c, CHALK, 0.35) + (255,))
    return img


# ---- counts from the TS game (defaults for the badge strip) ----------------------------------------------------
def _read(p):
    f = rp(p); return open(f, encoding='utf-8').read() if os.path.exists(f) else None


def _block(src, start):
    i = src.find(start)
    if i < 0: return None
    j = src.find('\n};', i); j2 = src.find('\n];', i); ends = [x for x in (j, j2) if x > 0]
    return src[i:min(ends)] if ends else src[i:]


def counts():
    """Each count: (value, source, note). Missing sources fall back to None so the config value is used."""
    out = {}
    a = _read('src/game/arenas.ts'); b = a and _block(a, 'export const ARENAS')
    out['arenas'] = (len(re.findall(r"^\s+id: '", b, re.M)) if b else None, 'src/game/arenas.ts ARENAS', 'ids in the record')
    s = _read('src/game/story.ts')
    m = s and re.search(r'ladder = order\.slice\(0, (\d+)\)', s)
    pushed = s and len(re.findall(r"stages\.push\(\{ opponent:", s))
    fb = s and _block(s, 'export const FIGHTERS')
    nf = len(re.findall(r"^    id: '", fb, re.M)) if fb else None
    out['tower_floors'] = ((int(m.group(1)) + (pushed or 0)) if m else None, 'src/game/story.ts buildTower',
                           f'{m.group(1) if m else "?"} challengers + {pushed} Black Taw; {nf} fighters in FIGHTERS')
    mm = _read('src/game/marbles.ts'); pm = _read('src/core/premium.ts')
    mb = mm and _block(mm, 'export const MARBLES')
    ids = re.findall(r"^\s+(\w+): \{ id: '", mb, re.M) if mb else []
    sig = [i for i in ids if i != 'mib']
    lists = {k: len(re.findall(r"look: look\('", _block(pm, f'export const {k}') or '')) for k in ('PREMIUM', 'EARNED', 'FREE_NAMED')} if pm else {}
    out['named_marbles'] = ((len(sig) + sum(lists.values())) if (sig and lists) else None, 'src/game/marbles.ts MARBLES + src/core/premium.ts',
                            f"{len(sig)} fighter marbles (the generic 'mib' left out) + PREMIUM {lists.get('PREMIUM')} + EARNED {lists.get('EARNED')} + FREE_NAMED {lists.get('FREE_NAMED')}")
    c = _read('src/services/catalog.ts'); cb = c and _block(c, 'export const ACHIEVEMENTS')
    out['achievements'] = (len(re.findall(r"^\s+[A-Z0-9_]+: \{ title:", cb, re.M)) if cb else None, 'src/services/catalog.ts ACHIEVEMENTS', 'Steam achievement ids')
    r = _read('src/net/room.ts'); m = r and re.search(r'MAX_PLAYERS = (\d+)', r)
    out['players'] = (f'1-{m.group(1)}' if m else None, 'src/net/room.ts MAX_PLAYERS', 'online rooms; pass and play is 2-4 on one PC')
    p = _read('src/ai/profiles.ts')
    out['bot_levels'] = (len(re.findall(r"^\s+\w+: \{ id: '\w+', label:", p, re.M)) if p else None, 'src/ai/profiles.ts', 'Quick Match bot skill levels')
    return out


def badge_items():
    cn = counts(); items = []
    for b in CFG['badges']:
        v = str(b['value']); src = 'config'
        if v.startswith('auto:'):
            key = v[5:]; val, where, note = cn.get(key, (None, '?', ''))
            if val is None: sys.exit(f"badge {key}: source missing ({where}); set a literal value in store-art.json")
            v = str(val); src = f'{where} ({note})'
        items.append((v, b['label'], col(b['colour']), src))
    return items


def badges(W=1090, H=120):
    items = badge_items(); n = len(items); gap = 14; bw = (W - 16 - gap * (n - 1)) // n
    img = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    for i, (v, label, c, _) in enumerate(items):
        x = 4 + i * (bw + gap); box = (x, 8, x + bw - 8, H - 16)
        sub, face = plate_base(W, H, box, c, radius=20, off=(6, 7))
        img = Image.alpha_composite(img, sub)
        mb = marble(11, c, seed=i); img.alpha_composite(mb, (box[2] - mb.width - 8, box[1] + 8))
        d = ImageDraw.Draw(img)
        fV = text_fit(d, v, 'display', 50, bw - 40, 800, 85); tw = d.textlength(v, font=fV)
        ink_text(img, (x + (bw - 8 - tw) / 2, 12), v, fV, mix(c, CHALK, 0.15), stroke=4, drop=(2, 4))
        d = ImageDraw.Draw(img); fL = text_fit(d, label, 'ui', 16, bw - 24, 800); tw = d.textlength(label, font=fL)
        d.text((x + (bw - 8 - tw) / 2, 74), label, font=fL, fill=CHALK + (255,))
    return img


def cmd_headers():
    os.makedirs(EXTRAS, exist_ok=True)
    for sec in CFG['sections']:
        p = os.path.join(EXTRAS, f"h{sec['num']}_{sec['id']}.png"); header(sec).save(p, optimize=True); print('header', p)


def cmd_badges():
    os.makedirs(EXTRAS, exist_ok=True)
    p = os.path.join(EXTRAS, 'badges.png'); badges().save(p, optimize=True); print('badges', p)
    for v, l, _, src in badge_items(): print(f'  {v:>6} {l:<16} {src}')


# ---- clips ----------------------------------------------------------------------------------------------------
CW, CH = 1280, 720


def _frame_at(path, t, tmp):
    out = os.path.join(tmp, f'f{abs(hash((path, t)))}.png')
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', str(t), '-i', path, '-frames:v', '1', out], check=True)
    return Image.open(out).convert('RGB')


def clip_overlay(clip, still):
    """The frame drawn over the video: a backdrop from the clip's own (blurred) frame, a caption in the display
    font, and an ink-outlined window with rounded corners where the video shows through."""
    c = col(clip['colour'])
    bg = ImageEnhance.Brightness(blur(cover(still, CW, CH), 18)).enhance(0.45).convert('RGBA')
    glow = Image.new('L', (CW, CH), 0); ImageDraw.Draw(glow).ellipse((CW * 0.1, CH * 0.2, CW * 0.9, CH * 1.1), fill=255)
    bg = paint(bg, blur(glow, 120), c, 70); bg = vignette(bg, 0.55)
    vw, vh = 992, 558; vx, vy = (CW - vw) // 2, CH - vh - 24
    win = Image.new('L', (CW, CH), 0); ImageDraw.Draw(win).rounded_rectangle((vx, vy, vx + vw, vy + vh), radius=22, fill=255)
    sh = paint(Image.new('RGBA', (CW, CH), (0, 0, 0, 0)), blur(shift(win, 6, 10), 14), (0, 0, 0), 200)
    top = Image.alpha_composite(bg, sh)
    top.putalpha(ImageOps.invert(win))
    ol = Image.new('L', (CW, CH), 0); ImageDraw.Draw(ol).rounded_rectangle((vx - 3, vy - 3, vx + vw + 3, vy + vh + 3), radius=24, outline=255, width=7)
    top = paint(top, ol, INK); ol2 = Image.new('L', (CW, CH), 0)
    ImageDraw.Draw(ol2).rounded_rectangle((vx - 3, vy - 3, vx + vw + 3, vy + vh + 3), radius=24, outline=255, width=3)
    top = paint(top, ol2, c)
    d = ImageDraw.Draw(top)
    f = text_fit(d, clip['caption'], 'display', 84, CW - 220, 800, 85); tw = d.textlength(clip['caption'], font=f)
    mb = marble(30, c, seed=3); gapx = 22; total = mb.width + gapx + tw; x0 = (CW - total) / 2
    bb = d.textbbox((0, 0), clip['caption'], font=f); ty = (vy - (bb[1] + bb[3])) / 2 - 2
    top.alpha_composite(mb, (int(x0), int(ty + (bb[1] + bb[3]) / 2 - mb.height / 2)))
    ink_text(top, (x0 + mb.width + gapx, ty), clip['caption'], f, CHALK, stroke=5, drop=(3, 5))
    return top, (vx, vy, vw, vh)


def cmd_clips():
    os.makedirs(EXTRAS, exist_ok=True); tmp = tempfile.mkdtemp(prefix='ringer-store-art-')
    try:
        for clip in CFG['clips']:
            if not clip.get('file'): print('clip', clip['id'], 'skipped (no input yet:', clip.get('_todo', ''), ')'); continue
            src = rp(clip['file']); start = float(clip.get('start', 0)); dur = min(12.0, float(clip.get('dur', 12)))
            still = _frame_at(src, start + dur / 2, tmp)
            top, (vx, vy, vw, vh) = clip_overlay(clip, still)
            tp = os.path.join(tmp, f"top-{clip['id']}.png"); top.save(tp)
            out = os.path.join(EXTRAS, f"clip_{clip['section']}_{clip['id']}.mp4")
            fc = (f"[0:v]setpts=PTS-STARTPTS,scale={vw}:{vh}:force_original_aspect_ratio=increase,crop={vw}:{vh},"
                  f"pad={CW}:{CH}:{vx}:{vy}:color=black,fps=30[v];[v][1:v]overlay=0:0,format=yuv420p[o]")
            subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', str(start), '-t', str(dur), '-i', src, '-loop', '1', '-i', tp,
                            '-filter_complex', fc, '-map', '[o]', '-an', '-t', str(dur), '-c:v', 'libx264', '-preset', 'slow',
                            '-crf', '18', '-movflags', '+faststart', out], check=True)
            print('clip', out, f'{dur:.1f}s', os.path.getsize(out) // 1024, 'KB')
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


# ---- review sheet ---------------------------------------------------------------------------------------------
def cmd_sheet():
    tmp = tempfile.mkdtemp(prefix='ringer-store-art-')
    try:
        SW = 2400; bgc = (24, 20, 40); items = []
        fL = font('ui', 22, 700); fH = font('display', 40, 800, 85)

        def thumb(path, maxw, maxh, label):
            im = Image.open(path); size = im.size; im = im.convert('RGBA')
            if im.getchannel('A').getextrema()[0] < 255:                   # show transparency on a checkerboard
                ck = Image.new('RGBA', im.size, (60, 60, 70, 255)); cd = ImageDraw.Draw(ck)
                for yy in range(0, im.height, 32):
                    for xx in range(0, im.width, 32):
                        if (xx // 32 + yy // 32) % 2: cd.rectangle((xx, yy, xx + 31, yy + 31), fill=(90, 90, 100, 255))
                ck.alpha_composite(im); im = ck
            im.thumbnail((maxw, maxh), Image.LANCZOS)
            return im, f'{label}  {size[0]}x{size[1]}'

        rows = []
        cap = [n for n in CFG['capsules'] if not n.startswith('_')]
        row = []
        for n in cap:
            spec = CFG['capsules'][n]; p = os.path.join(OUT, n + ('.jpg' if spec.get('jpg') else '.png'))
            if not os.path.exists(p): continue
            big = n in ('main_capsule', 'library_hero')
            row.append(thumb(p, 1160 if big else 560, 640 if not big else 380, n))
        rows.append(('Capsules (Steam slots, exact sizes)', row))
        hs = [thumb(os.path.join(EXTRAS, f"h{s['num']}_{s['id']}.png"), 1100, 150, f"h{s['num']}_{s['id']}") for s in CFG['sections'] if os.path.exists(os.path.join(EXTRAS, f"h{s['num']}_{s['id']}.png"))]
        bp = os.path.join(EXTRAS, 'badges.png')
        if os.path.exists(bp): hs = [thumb(bp, 1090, 120, 'badges')] + hs
        rows.append(('About-section plates (1100x150) and badge strip (1090x120), shown 1:1', hs))
        cl = []
        for clip in CFG['clips']:
            p = os.path.join(EXTRAS, f"clip_{clip['section']}_{clip['id']}.mp4")
            if not os.path.exists(p): continue
            dur = float(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', p], capture_output=True, text=True).stdout)
            fr = _frame_at(p, dur / 2, tmp); fp = os.path.join(tmp, f"s-{clip['id']}.png"); fr.save(fp)
            im, lab = thumb(fp, 560, 320, os.path.basename(p)); cl.append((im, f'{lab}  {dur:.1f}s'))
        rows.append(('Description clips (mid frame)', cl))
        # lay out: wrap each row's items
        layout = []; y = 30
        for title, its in rows:
            layout.append(('title', title, 30, y)); y += 60; x = 30; rh = 0
            for im, lab in its:
                if x + im.width > SW - 30: x = 30; y += rh + 46; rh = 0
                layout.append(('img', (im, lab), x, y)); x += im.width + 30; rh = max(rh, im.height)
            y += rh + 70
        notes = ['Badge counts and where they come from:'] + [f'  {v} {l}: {s}' for v, l, _, s in badge_items()]
        cn = counts(); notes.append(f"  bot levels: {cn['bot_levels'][0]} ({cn['bot_levels'][1]})")
        notes.append('Inputs: ' + ', '.join(sorted({v['shot'] for k, v in CFG['capsules'].items() if not k.startswith('_') and 'shot' in v})) + ' (HUD inpainted).')
        skipped = [c['id'] for c in CFG['clips'] if not c.get('file')]
        if skipped: notes.append('Clips waiting for Rust captures: ' + ', '.join(skipped))
        layout.append(('title', 'Counts', 30, y)); y += 56
        for t in notes: layout.append(('text', t, 30, y)); y += 32
        sheet = Image.new('RGB', (SW, y + 30), bgc); d = ImageDraw.Draw(sheet)
        for kind, v, x, yy in layout:
            if kind == 'title': d.text((x, yy), v, font=fH, fill=PAL['sun'])
            elif kind == 'text': d.text((x, yy), v, font=fL, fill=CHALK)
            else:
                im, lab = v; sheet.paste(im, (x, yy), im); d.text((x, yy + im.height + 8), lab, font=fL, fill=(200, 196, 220))
        p = os.path.join(OUT, 'review-sheet.png'); sheet.save(p, optimize=True); print('sheet', p, sheet.size)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


# ---- checks ---------------------------------------------------------------------------------------------------
def cmd_verify():
    bad = []
    for n, spec in CFG['capsules'].items():
        if n.startswith('_'): continue
        p = os.path.join(OUT, n + ('.jpg' if spec.get('jpg') else '.png'))
        if not os.path.exists(p): bad.append(f'{n}: missing'); continue
        im = Image.open(p)
        if list(im.size) != spec['size']: bad.append(f'{n}: {im.size} != {spec["size"]}')
        if spec.get('jpg') and im.format != 'JPEG': bad.append(f'{n}: not JPEG')
        if spec.get('transparent'):
            if im.mode != 'RGBA': bad.append(f'{n}: not RGBA')
            elif max(im.getpixel(c)[3] for c in [(0, 0), (im.width - 1, 0), (0, im.height - 1), (im.width - 1, im.height - 1)]) != 0: bad.append(f'{n}: corners not transparent')
    for s in CFG['sections']:
        p = os.path.join(EXTRAS, f"h{s['num']}_{s['id']}.png")
        if not os.path.exists(p) or Image.open(p).size != (1100, 150): bad.append(f'header {s["num"]} missing or wrong size')
    bp = os.path.join(EXTRAS, 'badges.png')
    if not os.path.exists(bp) or Image.open(bp).size != (1090, 120): bad.append('badges missing or wrong size')
    for c in CFG['clips']:
        if not c.get('file'): continue
        p = os.path.join(EXTRAS, f"clip_{c['section']}_{c['id']}.mp4")
        if not os.path.exists(p): bad.append(f'clip {c["id"]} missing'); continue
        pr = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_name,width,height,pix_fmt,codec_type:format=duration', '-of', 'json', p], capture_output=True, text=True)
        j = json.loads(pr.stdout); st = j['streams']
        if any(s['codec_type'] == 'audio' for s in st): bad.append(f'clip {c["id"]}: has audio')
        v = [s for s in st if s['codec_type'] == 'video'][0]
        if (v['codec_name'], v['width'], v['height'], v['pix_fmt']) != ('h264', CW, CH, 'yuv420p'): bad.append(f'clip {c["id"]}: {v}')
        if float(j['format']['duration']) > 12.0: bad.append(f'clip {c["id"]}: longer than 12 s')
    print('verify:', 'OK' if not bad else 'FAILED'); [print('  ', b) for b in bad]
    return not bad


CMDS = {'capsules': cmd_capsules, 'headers': cmd_headers, 'badges': cmd_badges, 'clips': cmd_clips, 'sheet': cmd_sheet, 'verify': cmd_verify}

if __name__ == '__main__':
    what = sys.argv[1] if len(sys.argv) > 1 else 'all'
    if what == 'all':
        for k in ('capsules', 'headers', 'badges', 'clips', 'sheet'): CMDS[k]()
        sys.exit(0 if cmd_verify() else 1)
    if what not in CMDS: sys.exit(f'usage: build.py {{{"|".join(list(CMDS) + ["all"])}}}')
    r = CMDS[what](); sys.exit(1 if r is False else 0)
