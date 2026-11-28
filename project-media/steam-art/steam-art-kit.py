# Steam store and library art for any of our apps, generalised from voxshift/scripts/steam-art.py (2026-11-28).
# Everything app-specific comes from a JSON config; the layout and Valve's rules stay the same:
#  - capsules carry the logo and art only (no taglines); the logo fills >= 1/3 of the image
#  - screenshots behind the logo are blurred, so no readable text besides the logo
#  - the library hero has no text and no logo at all (Steam's automatic check rejects app windows there)
#  - the library logo is the lockup alone on a transparent background
#
#   python steam-art-kit.py CONFIG.json OUT_DIR
#
# CONFIG.json (paths relative to the config file):
# {
#   "name": "Ringer 3D",                 wordmark text
#   "icon": "assets/icon.png",           square, ideally >= 512 px, transparent or full-bleed
#   "font": "seguibl.ttf",               a font in C:/Windows/Fonts (default Segoe UI Black)
#   "wordmark": [[255,255,255],[169,155,255],[111,240,220]],   left-to-right gradient stops
#   "bg": [[74,54,201],[29,20,96],[8,7,15]],                   glow, mid, dark
#   "accent": [111,240,220],                                   the second glow (bottom-right)
#   "hero": "waves" | "rings" | "grid" | "bars" | "particles", the abstract library hero
#   "hero_colors": [[169,155,255],[111,240,220]],
#   "key": "shots/a.png",                the screenshot behind the header/main capsule (front)
#   "second": "shots/b.png",             the tilted one behind it, and the tall capsules
#   "screenshots": ["shots/a.png", ...]  the store gallery, in page order (>= 1280x720, 16:9 best)
# }
import html, json, os, shutil, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

cfg_path, out = sys.argv[1], sys.argv[2]
cfg = json.load(open(cfg_path, encoding="utf-8"))
base = os.path.dirname(os.path.abspath(cfg_path))
P = lambda p: p if os.path.isabs(p) else os.path.join(base, p)
os.makedirs(os.path.join(out, "screenshots"), exist_ok=True)
NAME = cfg["name"]
FONT = "C:/Windows/Fonts/" + cfg.get("font", "seguibl.ttf")
black = lambda px: ImageFont.truetype(FONT, px)
icon = Image.open(P(cfg["icon"])).convert("RGBA")
GRAD = cfg.get("wordmark", [[255, 255, 255], [169, 155, 255], [111, 240, 220]])
STOPS = np.array(cfg.get("bg", [[74, 54, 201], [29, 20, 96], [8, 7, 15]]), np.float32)
ACCENT = np.array(cfg.get("accent", [111, 240, 220]), np.float32)
DARK = tuple(int(v) for v in STOPS[2])
KEY, SECOND = P(cfg["key"]), P(cfg.get("second", cfg["key"]))
warnings = []


def bg(w, h, dim=1.0):
    """the brand background: glow top-left, accent glow bottom-right, dark between"""
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    d = np.sqrt(((xx - w * .25) / w) ** 2 + ((yy - h * .15) / h) ** 2) / 1.05
    k = np.clip(d, 0, 1)[..., None]
    c = np.where(k < .42, STOPS[0] + (STOPS[1] - STOPS[0]) * (k / .42), STOPS[1] + (STOPS[2] - STOPS[1]) * ((k - .42) / .58))
    c += (np.exp(-(((xx - w * .8) / (w * .4)) ** 2 + ((yy - h * .9) / (h * .5)) ** 2)) * .22)[..., None] * ACCENT
    return Image.fromarray(np.clip(c * dim, 0, 255).astype(np.uint8), "RGB").convert("RGBA")


MARK = cfg.get("wordmark_text", NAME)   # may hold "\n" so a long name stacks on two lines in the logo


def wordmark(px, shadow=True):
    font = black(px)
    probe = ImageDraw.Draw(Image.new("L", (1, 1)))
    l, t, r, b = (int(round(v)) for v in probe.multiline_textbbox((0, 0), MARK, font=font, align="center", spacing=px // 8))
    pad = max(8, px // 6)
    w, h = r - l + 2 * pad, b - t + 2 * pad
    m = Image.new("L", (w, h), 0); ImageDraw.Draw(m).multiline_text((pad - l, pad - t), MARK, font=font, fill=255, align="center", spacing=px // 8)
    xs = np.linspace(0, 1, w); st = np.array(GRAD, np.float32); pos = np.linspace(0, 1, len(GRAD))
    rgb = np.repeat(np.stack([np.interp(xs, pos, st[:, c]) for c in range(3)], -1)[None], h, 0).astype(np.uint8)
    layer = Image.fromarray(np.dstack([rgb, np.array(m)]), "RGBA")
    res = Image.new("RGBA", (w, h + pad // 2), (0, 0, 0, 0))
    if shadow:
        sh = Image.new("RGBA", (w, h), (6, 4, 24, 0)); sh.putalpha(m.filter(ImageFilter.GaussianBlur(max(2, px // 12))).point(lambda v: int(v * .8)))
        res.alpha_composite(sh, (0, pad // 2))
    res.alpha_composite(layer, (0, 0))
    return res.crop(res.getbbox())


def lockup(height, gap=None, shadow=True):
    word = wordmark(int(height * 1.05), shadow)
    word = word.resize((int(word.width * height * .82 / word.height), int(height * .82)), Image.LANCZOS)
    ic = icon.resize((height, height), Image.LANCZOS)
    gap = gap if gap is not None else height // 5
    res = Image.new("RGBA", (height + gap + word.width, height), (0, 0, 0, 0))
    res.alpha_composite(ic, (0, 0)); res.alpha_composite(word, (height + gap, (height - word.height) // 2))
    return res


def stacked(width):
    word = wordmark(200)
    word = word.resize((width, int(word.height * width / word.width)), Image.LANCZOS)
    s = int(width * .42)
    ic = icon.resize((s, s), Image.LANCZOS)
    res = Image.new("RGBA", (width, s + int(s * .12) + word.height), (0, 0, 0, 0))
    res.alpha_composite(ic, ((width - s) // 2, 0)); res.alpha_composite(word, (0, s + int(s * .12)))
    return res


def window(path, w, radius=None, tilt=0, soft=True, dim=1.0):
    """a screenshot as a floating window, out of focus by default (no readable text besides the logo)"""
    im = Image.open(path).convert("RGBA")
    h = int(im.height * w / im.width)
    im = im.resize((w, h), Image.LANCZOS)
    if soft: im = im.filter(ImageFilter.GaussianBlur(max(2.5, w / 220)))
    if dim < 1: im = Image.blend(Image.new("RGBA", im.size, DARK + (255,)), im, dim)
    radius = radius or max(6, w // 70)
    m = Image.new("L", (w, h), 0); ImageDraw.Draw(m).rounded_rectangle((0, 0, w - 1, h - 1), radius, fill=255)
    im.putalpha(m)
    p = max(20, w // 18)
    res = Image.new("RGBA", (w + 2 * p, h + 2 * p), (0, 0, 0, 0))
    sh = Image.new("L", res.size, 0); ImageDraw.Draw(sh).rounded_rectangle((p, p + p // 3, p + w, p + h + p // 3), radius, fill=200)
    shadow = Image.new("RGBA", res.size, (0, 0, 0, 0)); shadow.putalpha(sh.filter(ImageFilter.GaussianBlur(p // 2)))
    res.alpha_composite(shadow); res.alpha_composite(im, (p, p))
    return res.rotate(tilt, Image.BICUBIC, expand=True) if tilt else res


def save(img, name, size):
    assert img.size == size, (name, img.size, size)
    img.save(os.path.join(out, name)) if name.endswith("_logo.png") else img.convert("RGB").save(os.path.join(out, name))


def fit(img, max_w, max_h=None):
    if img.width > max_w: img = img.resize((max_w, int(img.height * max_w / img.width)), Image.LANCZOS)
    if max_h and img.height > max_h: img = img.resize((int(img.width * max_h / img.height), max_h), Image.LANCZOS)
    return img


def header(w=920, h=430):
    c = bg(w, h)
    win = window(KEY, int(w * .80), dim=.55)
    c.alpha_composite(win, ((w - win.width) // 2 + int(w * .14), int(h * .30)))
    lg = fit(lockup(int(h * .30)), int(w * .84))
    c.alpha_composite(lg, ((w - lg.width) // 2, int(h * .12)))
    return c
save(header(), "header_capsule.png", (920, 430))
save(header(), "library_header.png", (920, 430))

s = bg(462, 174)
lg = fit(lockup(118, gap=14), 430, 150)
s.alpha_composite(lg, ((462 - lg.width) // 2, (174 - lg.height) // 2))
save(s, "small_capsule.png", (462, 174))

m = bg(1232, 706)
m.alpha_composite(window(SECOND, 600, tilt=4, dim=.6), (10, 300))
m.alpha_composite(window(KEY, 860, dim=.7), (360, 260))
lg = fit(lockup(200), int(1232 * .82)); m.alpha_composite(lg, ((1232 - lg.width) // 2, 70))
save(m, "main_capsule.png", (1232, 706))


def tall(w, h):
    c = bg(w, h)
    st = stacked(int(w * .84))
    top = int(h * .07)
    y = top + st.height + int(h * .04)
    win = window(SECOND, max(int(w * 1.25), int((h - y) * 16 / 9)), dim=.7)
    # the window is wider than the capsule, so its top edge reads as a hard seam: fade it into the background
    fade = int(win.height * .22)
    ramp = np.ones((win.height, 1), np.float32); ramp[:fade, 0] = np.linspace(0, 1, fade) ** 1.5
    a = np.array(win.getchannel("A"), np.float32) * ramp
    win.putalpha(Image.fromarray(a.astype(np.uint8), "L"))
    c.alpha_composite(win, ((w - win.width) // 2, y - fade // 3))
    c.alpha_composite(st, ((w - st.width) // 2, top))
    return c
save(tall(748, 896), "vertical_capsule.png", (748, 896))
save(tall(600, 900), "library_capsule.png", (600, 900))

p = bg(1438, 810, dim=.55)
g = Image.open(KEY).convert("RGBA").resize((1438, 810), Image.LANCZOS).filter(ImageFilter.GaussianBlur(10))
g.putalpha(38); p.alpha_composite(g, (0, 0))
save(p, "page_background.png", (1438, 810))


# --- library hero 3840x1240: abstract, no text, no logo, densest in the centred 860x380 safe area
def hero_art(w=3840, h=1240):
    c = bg(w, h)
    cols = cfg.get("hero_colors", [GRAD[-2], GRAD[-1]])
    lerp = lambda t: tuple(int(a + (b - a) * t) for a, b in zip(cols[0], cols[-1]))
    glow = Image.new("RGBA", (w, h), (0, 0, 0, 0)); G = ImageDraw.Draw(glow)
    lines = Image.new("RGBA", (w, h), (0, 0, 0, 0)); L = ImageDraw.Draw(lines)
    rng = np.random.default_rng(7)
    style = cfg.get("hero", "waves")
    if style == "waves":
        xs = np.linspace(0, w, 900)
        for k in range(9):
            t = k / 8; col = lerp(t)
            amp = h * (0.10 + 0.16 * np.sin(np.pi * t))
            env = np.exp(-((xs - w / 2) / (w * 0.30)) ** 2)
            f1, f2, ph = 2.2 + 1.3 * t, 7 + 3 * rng.random(), rng.random() * 6.28
            ys = h / 2 + amp * env * (np.sin(xs / w * f1 * 6.28 + ph) * 0.7 + np.sin(xs / w * f2 * 6.28 + ph * 2) * 0.3)
            pts = list(zip(xs.tolist(), ys.tolist()))
            G.line(pts, fill=col + (120,), width=26); L.line(pts, fill=col + (235,), width=5)
    elif style == "rings":                       # concentric rings, like a target / marble arena
        for k in range(12):
            t = k / 11; col = lerp(t); r = 90 + k * 95
            box = (w / 2 - r * 1.6, h / 2 - r * .62, w / 2 + r * 1.6, h / 2 + r * .62)
            G.ellipse(box, outline=col + (110,), width=30); L.ellipse(box, outline=col + (230,), width=6)
        for _ in range(26):
            a = rng.random() * 6.28; rr = 200 + rng.random() * 1000; x, y = w / 2 + np.cos(a) * rr * 1.6, h / 2 + np.sin(a) * rr * .62
            s = 18 + rng.random() * 40; col = lerp(rng.random())
            G.ellipse((x - s * 2, y - s * 2, x + s * 2, y + s * 2), fill=col + (90,)); L.ellipse((x - s, y - s, x + s, y + s), fill=col + (255,))
    elif style == "grid":                        # a board in perspective (chess, tiles)
        horizon, n = h * .18, 16
        for i in range(n + 1):
            x0 = w / 2 + (i - n / 2) * 360; col = lerp(i / n)
            G.line([(w / 2 + (x0 - w / 2) * .08, horizon), (x0, h)], fill=col + (100,), width=22)
            L.line([(w / 2 + (x0 - w / 2) * .08, horizon), (x0, h)], fill=col + (220,), width=5)
        for j in range(1, 14):
            y = horizon + (h - horizon) * (j / 13) ** 1.8; col = lerp(j / 13)
            G.line([(0, y), (w, y)], fill=col + (100,), width=18); L.line([(0, y), (w, y)], fill=col + (220,), width=4)
    elif style == "bars":                        # a spectrum / step sequencer
        n = 64; bw = w / n
        for i in range(n):
            x = i * bw; env = np.exp(-((x - w / 2) / (w * .32)) ** 2); hh = h * (.08 + .62 * env * (.45 + .55 * rng.random()))
            col = lerp(i / (n - 1)); box = (x + bw * .18, h / 2 - hh / 2, x + bw * .82, h / 2 + hh / 2)
            G.rounded_rectangle(box, 14, fill=col + (90,)); L.rounded_rectangle(box, 14, outline=col + (240,), width=5)
    elif style == "particles":                   # glowing motes / gems drifting toward the centre
        for _ in range(420):
            x = rng.normal(w / 2, w * .22); y = rng.normal(h / 2, h * .22); s = 4 + rng.random() ** 3 * 46; col = lerp(rng.random())
            G.regular_polygon((x, y, s * 2.2), 4, rotation=45, fill=col + (70,)); L.regular_polygon((x, y, s), 4, rotation=45, fill=col + (255,))
    c.alpha_composite(glow.filter(ImageFilter.GaussianBlur(30)))
    c.alpha_composite(lines.filter(ImageFilter.GaussianBlur(1.2)))
    return c
save(hero_art(), "library_hero.png", (3840, 1240))

L = Image.new("RGBA", (1280, 720), (0, 0, 0, 0))
lg = fit(lockup(300, gap=50), 1200, 640)
L.alpha_composite(lg, ((1280 - lg.width) // 2, (720 - lg.height) // 2))
save(L, "library_logo.png", (1280, 720))

icon.resize((256, 256), Image.LANCZOS).save(os.path.join(out, "shortcut_icon.png"))
ci = Image.new("RGBA", (184, 184), DARK + (255,)); ci.alpha_composite(icon.resize((184, 184), Image.LANCZOS))
ci.convert("RGB").save(os.path.join(out, "community_icon.jpg"), quality=95)
if icon.width < 256: warnings.append(f"icon is only {icon.width}px; the 256 shortcut icon is upscaled")

# --- screenshots: copied as 1920x1080 (letterboxed on the brand dark if not 16:9; Steam wants >= 1280x720)
shots = []
for i, sp in enumerate(cfg.get("screenshots", []), 1):
    im = Image.open(P(sp)).convert("RGB")
    if im.width < 1280 or im.height < 720: warnings.append(f"{sp} is {im.size}, under Steam's 1280x720 minimum")
    name = f"{i:02d}-{os.path.splitext(os.path.basename(sp))[0]}.png"
    if abs(im.width / im.height - 16 / 9) < .01:
        im = im.resize((1920, 1080), Image.LANCZOS)
    else:
        warnings.append(f"{sp} is {im.size}, not 16:9: letterboxed")
        f = fit(im, 1920, 1080); c = Image.new("RGB", (1920, 1080), DARK); c.paste(f, ((1920 - f.width) // 2, (1080 - f.height) // 2)); im = c
    im.save(os.path.join(out, "screenshots", name)); shots.append(name)

ROWS = [
    ("Header capsule", "header_capsule.png", "920x430", "Store front page, search, recommendations. Logo and art only."),
    ("Small capsule", "small_capsule.png", "462x174", "Lists and search (shown as small as 120x45). Logo must stay readable."),
    ("Main capsule", "main_capsule.png", "1232x706", "Front-page carousel. Logo and art only."),
    ("Vertical capsule", "vertical_capsule.png", "748x896", "Seasonal sales and some front-page sections."),
    ("Page background", "page_background.png", "1438x810", "Behind the store page. Subtle, not bright."),
    ("Library capsule", "library_capsule.png", "600x900", "The player's library grid."),
    ("Library header", "library_header.png", "920x430", "Library lists and recent games."),
    ("Library hero", "library_hero.png", "3840x1240", "Top of the library page. No text; the logo goes on top of it."),
    ("Library logo", "library_logo.png", "1280x720", "Placed over the hero. Transparent PNG."),
    ("Shortcut icon", "shortcut_icon.png", "256x256", "Desktop shortcut; Steam makes the .ico."),
    ("Community icon", "community_icon.jpg", "184x184", "Community hub and friends list."),
]
rows = "".join(f'<section><h2>{html.escape(n)} <small>{s}</small></h2><p>{html.escape(r)}</p>'
               f'<div class="{"chk" if f.endswith("_logo.png") else ""}"><img src="{f}" alt="{html.escape(n)}"></div></section>' for n, f, s, r in ROWS)
gal = "".join(f'<figure><img src="screenshots/{f}"><figcaption>{f}</figcaption></figure>' for f in shots)
with open(os.path.join(out, "steam-review.html"), "w", encoding="utf-8") as fh:
    fh.write(f"""<!doctype html><meta charset="utf-8"><title>{html.escape(NAME)} Steam art</title>
<style>body{{background:#1b2838;color:#c7d5e0;font:15px/1.5 "Segoe UI",sans-serif;margin:24px}}h1{{color:#fff}}
h2{{color:#fff;font-size:18px;margin:28px 0 4px}}small{{color:#8f98a0;font-weight:400}}p{{margin:0 0 8px;color:#8f98a0}}
img{{max-width:100%;display:block;box-shadow:0 2px 12px #0008}}.chk{{background:repeating-conic-gradient(#555 0 25%,#333 0 50%) 0 0/24px 24px;display:inline-block}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(420px,1fr));gap:16px}}figure{{margin:0}}figcaption{{color:#8f98a0}}
.libprev{{position:relative}}.libprev .lg{{position:absolute;left:3%;bottom:6%;width:22%;box-shadow:none}}</style>
<h1>{html.escape(NAME)}: Steam store and library art</h1><p>Generated by steam-art-kit.py from the app's icon and real screenshots. Nothing here is uploaded.</p>
{rows}<section><h2>Library page preview</h2><div class="libprev"><img src="library_hero.png"><img class="lg" src="library_logo.png"></div></section>
<section><h2>Screenshots <small>1920x1080</small></h2><div class="grid">{gal}</div></section>""")
print(json.dumps({"out": out, "files": sorted(os.listdir(out)), "screenshots": len(shots), "warnings": warnings}))
