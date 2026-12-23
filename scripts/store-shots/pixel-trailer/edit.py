"""The pixel trailer: 34 bars at 150 BPM (54.4 s), 60 fps, a beat is 24 frames.
    edit.py OUT MP4 [--sheet PNG] [--from BAR --to BAR]
OUT holds the takes (shoot.sh) with their pix.npy (prep.py). Scenes draw on the 480x270 grid; ffmpeg
scales by exactly four with NVENC. Hits come from each take's log, so bursts, freezes and clacks sit
on the real impacts."""
import math, os, re, subprocess, sys
from multiprocessing import Pool
import cv2
import numpy as np
from PIL import Image
from pixelkit import *
import music

OUT = sys.argv[1] if len(sys.argv) > 1 else '.'
B, BAR, BARS = 24, 96, 34
N = BARS * BAR
SFX = os.environ.get('SFX', os.path.join(REPO, 'rust/target-windows-depot/assets/sfx'))


class Take:
    """A filmed take: frames on the grid, and its hits (frame, x, y, strength) on the grid."""
    def __init__(self, name):
        self.name = name
        self.pix = np.load(f'{OUT}/{name}/pix.npy', mmap_mode='r')
        log = open(f'{OUT}/{name}/run.log', errors='ignore').read()
        self.ev = [(k, int(f), int(x) / 4, int(y) / 4, int(s)) for k, f, x, y, s in re.findall(r'film (\S+) f=(\d+) x=(-?\d+) y=(-?\d+) s=(\d+)', log)]
        last, ev = {}, []
        for e in self.ev:                    # a boost pad reports every frame on it: one event
            if e[0].startswith('race-') and e[1] - last.get(e[0], -99) < 60:
                last[e[0]] = e[1]
                continue
            last[e[0]] = e[1]
            ev.append(e)
        self.ev = ev
        shot = next((e[1] for e in self.ev if e[0] == 'shot'), 0)
        self.shot = shot
        self.hit = next((e for e in self.ev if e[0] == 'hit-marble' and e[1] > shot), ('', shot + 12, W / 2, H / 2, 100))

    def at(self, i):
        return self.pix[int(max(0, min(len(self.pix) - 1, i)))].copy()


_takes = {}


def take(n):
    if n not in _takes:
        _takes[n] = Take(n)
    return _takes[n]


class Hit:
    """A take timed so its first impact lands on frame `on`: slow in, a freeze, slow out."""
    def __init__(self, name, on, pre=.45, post=.5, stop=7, col=SUN, big=1.0):
        self.n, self.on, self.pre, self.post, self.stop, self.col, self.big = name, on, pre, post, stop, col, big

    def src(self, t):
        h = take(self.n).hit[1]
        d = t - self.on
        return h + d * self.pre if d < 0 else h if d < self.stop else h + (d - self.stop) * self.post

    def when(self, f):
        """The edit frame at which source frame f shows."""
        d = f - take(self.n).hit[1]
        return self.on + (d / self.pre if d < 0 else 0 if d == 0 else self.stop + d / self.post)

    def draw(self, t):
        k = take(self.n)
        c = k.at(self.src(t))
        d = t - self.on
        if 0 <= d < 5:          # punch in on the hit
            z = 1.16 - d * .03
            x, y = k.hit[2], k.hit[3]
            c = cv2.warpAffine(c, np.float32([[z, 0, x - x * z], [0, z, y - y * z]]), (W, H), flags=cv2.INTER_NEAREST, borderMode=cv2.BORDER_REPLICATE)
        burst(c, k.hit[2], k.hit[3], d, self.col, self.big, 3)
        n = 0
        for kind, f, x, y, s in k.ev:
            w = t - self.when(f)
            if f <= k.hit[1] + 1 or not (0 <= x < W and 0 <= y < H) or w < 0 or w > 24:
                continue
            if kind == 'capture':
                blit_c(c, small('+1', SUN, 2), x, y - 10 - w * .8)
                burst(c, x, y, w, PAL['mint'], .7, f)
            elif s > 55 and n < 4:
                n += 1
                burst(c, x, y, w, CHALK, .38, f)
        return shake(c, d, 5 * self.big)

    def sounds(self, at, length):
        out = []
        for kind, f, x, y, s in take(self.n).ev:
            w = self.when(f)
            if kind.startswith('hit') and 0 <= w < length and s > 14:
                out.append((at + w, 'clack', s, x / W * 2 - 1))
        out.append((at + self.on, 'boom', .55 * self.big))
        return sorted(out, key=lambda e: e[0])[:26]


# ---- scenes: f(t) -> canvas, t in frames from the scene's start ----------------------------------------
def bars(c, h):
    if h > 0:
        c[:h] = INK
        c[H - h:] = INK
    return c


def open_marble(t):
    k = take('desk-chase')
    c = k.at(k.shot - 60 + t * .5)
    bars(c, 26)
    return slam(c, 'ONE MARBLE.', 46, W / 2, 66, t - 14, [SUN], out_at=66)


H_OPEN = Hit('desk-low', BAR, pre=.4, post=.3, stop=30, big=1.7)


def open_hit(t):
    c = H_OPEN.draw(t)
    d = t - BAR
    if 0 <= d < 10:      # one impact frame in two inks (held, never strobed: photosensitive viewers)
        g = c.astype(int).sum(2) > 330
        a, b = SUN, PAL['cherry']
        c = np.where(g[..., None], np.uint8(a), np.uint8(b)).astype(np.uint8)
        burst(c, take('desk-low').hit[2], take('desk-low').hit[3], d, SUN, 1.7, 3)
    bars(c, 26 if d < 0 else int(26 * (1 - d / 5)))
    if d < 0:
        slam(c, 'THIRTEEN TARGETS.', 40, W / 2, 64, t - 22, [CHALK], stagger=1)
    return c


_wm = {}


def logo(w=330):
    if w not in _wm:
        _wm[w] = wordmark(w)
    return _wm[w]


def logo_slam(c, t, cy=104):
    if t < 0:
        return c
    z = 1 if t > 7 else 1 + (1 - t / 7) ** 2 * 2.6
    s = logo()
    if t > 6 and (t - 40) % 96 < 14:       # a shine runs over it
        s = s.copy()
        yy, xx = np.mgrid[0:s.shape[0], 0:s.shape[1]]
        m = (np.abs(xx + yy * .6 - ((t - 40) % 96) / 14 * (s.shape[1] + 80)) < 9) & (s[..., 3] > 0) & (s[..., :3].astype(int).sum(2) > 190)
        s[m] = (255, 255, 255, 255)
    return blit_c(c, scale(s, z) if z != 1 else s, W / 2, cy + (math.sin(t / 19) * 2 if t > 20 else 0))


def title(t):
    c = rays(t, PAL['nova'], mix(PAL['nova'], INK, .28), W / 2, 104)
    d = t - B
    for i in range(13):                      # marbles roll through underneath
        x = -60 + ((t * 3.1 + i * 44) % (13 * 44))
        blit_c(c, team(i, 17, x / 17), x, 236 + (2 if i % 2 else 0))
    if d >= 0:
        burst(c, W / 2, 104, d, SUN, 2.2, 8)
        logo_slam(c, d)
        if d > 34:
            p = plate('THE PLAYGROUND MARBLE GAME', PAL['ember'], 1)
            blit_c(c, p, W / 2, 182 + (1 - out_back((d - 34) / 10)) * 120)
    return shake(c, d - 6, 6)


FIELDS = [('desk-chase', 'THE DESK', 'ember'), ('street-low', 'THE CUL-DE-SAC', 'sun'), ('lawn-orbit', 'THE BACK LAWN', 'jade'), ('beach-low', 'THE BEACH', 'cherry'),
          ('ice-top', 'THE FROZEN LAKE', 'volt'), ('gravel-low', 'THE GRAVEL PIT', 'nova'), ('golf-chase', 'THE MINI-GOLF COURSE', 'mint')]
F_HITS = [Hit(n, 2 * B, col=PAL[c] if c != 'nova' else CHALK) for n, _, c in FIELDS]


def field(i):
    def f(t):
        c = F_HITS[i].draw(t)
        p = plate(FIELDS[i][1], PAL[FIELDS[i][2]], 2)
        x = -p.shape[1] + (p.shape[1] + 14) * out_back((t - 14) / 12, 1.2)
        blit(c, p, x, H - 42)
        num = small(f'{i + 1}/7', CHALK, 2)
        return blit(c, num, W - num.shape[1] - 12, H - 32) if t > 20 else c
    return f


def seven(t):
    """All seven side by side in slanted strips."""
    c = np.zeros((H, W, 3), np.uint8)
    for i, (n, _, _) in enumerate(FIELDS):
        k = take(n)
        q = out_back((t - i * 3) / 14, .8)
        src = k.at(k.hit[1] + 10 + t * .5)
        w = W / 7
        x0 = i * w + (YY - H / 2) * -.22
        m = (XX >= x0 - (30 if i == 0 else 0)) & (XX < x0 + w + (40 if i == 6 else 0))
        off = int((1 - q) * (H if i % 2 else -H))
        sh = int(k.hit[2] - (i + .5) * w)
        s = np.roll(np.roll(src, -sh, 1), off, 0)
        m &= (YY - off >= 0) & (YY - off < H)
        c[m] = s[m]
        c[(np.abs(XX - x0) < 2) & (i > 0)] = INK
    if t > 40:
        slam(c, 'SEVEN FIELDS', 56, W / 2, H / 2 + 4, t - 40, RAINBOW, stagger=1)
    return c


H_KEEP = Hit('beach-orbit', B, pre=.4, post=.32, stop=6, big=1.3)
DROP = [12 + i * 12 for i in range(13)]


def keep(t):
    c = H_KEEP.draw(t)
    y0 = 214
    p = panel(13 * 30 + 18, 40, CHALK, PAL['sun'])
    blit_c(c, p, W / 2, y0 + 20 + (1 - out_back(t / 14, 1.1)) * 80)
    for i, d in enumerate(DROP):
        x = W / 2 - 6 * 30 + i * 30 + 2
        if t < d - 10:
            if t > 12:
                cv2.circle(c, (int(x), y0 + 20), 9, mix(CHALK, INK, .2), -1)
            continue
        k = t - d
        y = y0 + 19 + (0 if k >= 14 else -abs(math.sin(k / 14 * math.pi)) * 14 if k >= 0 else k * k * 2.2 * -1)
        blit_c(c, team(i, 12, .4 * i + min(k, 14) * .12), x, y)
        if 0 <= k < 14:
            burst(c, x, y0 + 20, k + 3, SUN, .35, i)
    slam(c, 'KNOCK ONE OUT,', 42, W / 2, 48, t - 8, [CHALK], out_at=78)
    if t > 92:
        slam(c, "IT'S YOURS.", 56, W / 2, 52, t - 92, [SUN])
    return c


RACE = [float(v) for v in os.environ.get('RACE', '.2,.2,.2').split(',')]      # seconds into takes race-a, b, c


def race(i):
    def f(t):
        k = take('race-' + 'abc'[i])
        c = k.at(RACE[i] * 60 + t)
        boost = min([t - (e[1] - RACE[i] * 60) for e in k.ev if e[0] in ('race-boost', 'race-jump') and 0 <= t - (e[1] - RACE[i] * 60) < 40] or [99])
        speed_lines(c, t, 1.6 if boost < 40 else .5)
        for e in k.ev:
            w = t - (e[1] - RACE[i] * 60)
            if 0 <= w < 24 and e[0].startswith('race-star'):
                burst(c, W / 2, 150, w, SUN, .8, e[1])
                blit_c(c, small('+1 STAR', SUN, 2), W / 2, 118 - w)
            if 0 <= w < 30 and e[0] == 'race-checkpoint':
                p = plate('CHECKPOINT', PAL['jade'], 2)
                blit_c(c, p, W / 2, 70 + (1 - out_back(w / 9)) * -90)
        if i == 0:
            slam(c, 'MARBLE', 60, W / 2, 60, t - 10, [PAL['volt']], out_at=88)
            slam(c, 'MOUNTAIN', 60, W / 2, 116, t - 22, [CHALK], out_at=92)
        else:
            p = plate(['', 'JUMPS, BOOSTS, SHORTCUTS', 'BEAT YOUR OWN GHOST'][i], PAL['volt'], 2)
            blit(c, p, -p.shape[1] + (p.shape[1] + 14) * out_back((t - 16) / 12, 1.2), H - 42)
        return shake(c, boost, 4)
    return f


SPINS = [('spin-a', ('EMBER', 'BLACK HOLE', 'COMET')), ('spin-b', ("DRAGON'S EYE", 'GOLDEN TAW', 'THUNDERBALL')), ('spin-c', ('CANDY SWIRL', 'AURORA', 'SUNSET'))]


def spin(i):
    def f(t):
        c = take(SPINS[i][0]).at(t)
        rng = np.random.RandomState(i)
        for j in range(3):
            x = [107, 240, 372][j]
            d = t - 12 - j * 10
            if d < 0:
                continue
            p = plate(SPINS[i][1][j], [PAL['ember'], PAL['nova'], PAL['volt']][j])
            blit_c(c, p, x, 226 + (1 - out_back(d / 10)) * 70)
            for s in range(4):               # twinkles
                q = (t + rng.randint(48)) % 48
                sx, sy = x + rng.randint(-52, 52), 130 + rng.randint(-56, 40)
                r = [0, 1, 3, 5, 3, 1][q // 3] if q < 18 else 0
                if r:
                    c[max(0, sy - r):sy + r + 1, sx] = 255
                    c[sy, max(0, sx - r):sx + r + 1] = 255
        if i == 0:
            slam(c, 'COLLECT THEM ALL', 44, W / 2, 46, t - 6, RAINBOW, stagger=1)
        return c
    return f


def wall(t):
    c = np.empty((H, W, 3), np.uint8)
    c[:] = mix(PAL['nova'], INK, .6)
    for y in range(-1, 7):
        for x in range(-1, 10):
            k = (x * 7 + y * 5) % 13
            px = x * 56 + (28 if y % 2 else 0) + (t * .8 % 56) * (1 if y % 2 else -1)
            blit_c(c, team(k, 25, t * .06 * (1 if y % 2 else -1) + k), px, y * 48 + 22)
    c[(np.abs(YY - 135) < 42)] = INK
    c[(np.abs(np.abs(YY - 135) - 38) < 1.5)] = SUN
    slam(c, 'EVERY ONE EARNED.', 44, W / 2, 142, t - 6, [CHALK], stagger=1)
    return c


RIVALS = [('TIDE', 1), ('PIP', 4), ('JADE', 2), ('VOLT', 6), ('RIME', 11), ('IRONSIDE', 7), ('NOVA', 3), ('OBSIDIAN', 9)]


def tower(t):
    """Drawn, not filmed: the Tower's eight floors, one rival knocked off each beat."""
    FH = 66
    k = min(7, t // B)
    q = (t % B) / B if t < 8 * B else 1
    pos = k + (ease((q - .55) / .45) if q > .55 and k < 7 else 0)
    cam = pos * FH
    v = np.clip((YY + cam * .35) / 420, 0, 1)
    c = dither(mix(PAL['nova'], INK, .72), mix(PAL['cherry'], PAL['nova'], .45), np.clip((YY - cam * .30) / 330, 0, 1))
    rng = np.random.RandomState(2)
    for _ in range(70):
        x, y = rng.randint(W), rng.randint(-260, 230)
        yy = int(y + cam * .25)
        if 0 <= yy < H - 1 and (t // 8 + x) % 5:
            c[yy:yy + 1 + x % 2, x:x + 1 + x % 2] = CHALK
    my = int(-70 + cam * .3)
    blit_c(c, ball(26, (255, 244, 214), (235, 214, 170), .3, 2), 214, my)
    for i, (cx, cy) in enumerate(((60, 150), (430, 60), (150, 20), (40, -90))):     # clouds
        y = int(cy + cam * .6)
        for dx, r in ((-22, 9), (0, 15), (20, 11)):
            cv2.circle(c, (int(cx + dx + math.sin(t / 60 + i) * 5), y), r, mix(PAL['nova'], CHALK, .35), -1)
    X = 326
    for fl in range(-1, 9):
        y1 = int(212 + cam - fl * FH) + 26
        y0 = y1 - FH
        if y0 > H or y1 < -20:
            continue
        hue = [PAL['tide'], PAL['sun'], PAL['jade'], PAL['volt'], (150, 200, 255), PAL['ember'], PAL['nova'], (70, 60, 110)][fl % 8] if fl >= 0 else PAL['nova']
        wall_, dark = mix(hue, INK, .42), mix(hue, INK, .62)
        w = 92 - max(0, fl) * 3
        ys, ye = max(0, y0), min(H, y1)
        if fl == 8:                                     # battlements and a flag
            for bx in range(X - 72, X + 72, 24):
                c[max(0, y1 - 24):max(0, min(H, y1 - 7)), bx - 2:bx + 16] = INK
                c[max(0, y1 - 22):max(0, min(H, y1 - 7)), bx:bx + 14] = mix((70, 60, 110), INK, .3)
            if y1 - 80 > 0:
                c[y1 - 74:y1 - 22, X - 1:X + 2] = CHALK
                for fx in range(34):
                    fy = y1 - 72 + int(math.sin(fx / 5 - t / 5) * 2)
                    c[max(0, fy - 1):fy + 18, X + 2 + fx] = INK
                    c[max(0, fy):fy + 17, X + 2 + fx] = SUN if (fx // 6 + 1) % 2 else PAL['ember']
            continue
        c[ys:ye, X - w - 3:X + w + 3] = INK
        c[ys:ye, X - w:X + w] = wall_
        for by in range(y0, y1, 9):                     # bricks
            if 0 <= by < H:
                c[by, X - w:X + w] = dark
            for bx in range(X - w + ((by - y0) // 9 % 2) * 9, X + w, 18):
                c[max(0, by):max(0, min(H, by + 9)), bx] = dark
        c[ys:ye, X + w - 16:X + w] = (c[ys:ye, X + w - 16:X + w] * .8).astype(np.uint8)
        for a, col in ((0, INK), (2, hue), (7, mix(hue, INK, .3))):     # the ledge
            c[max(0, y1 - 9 + a):max(0, min(H, y1)), X - w - 9 + a // 3:X + w + 9 - a // 3] = col
    for fl, (name, look) in enumerate(RIVALS):           # rivals, then you
        y = 212 + cam - fl * FH
        if not -40 < y < H + 40:
            continue
        d = t - fl * B
        r = 17 if fl < 7 else 21
        if d < 0:
            blit_c(c, team(look, r, math.sin(t / 9 + fl) * .3), X + 34, y - (r - 17))
            n = small(name, CHALK)
            blit_c(c, n, X + 34, y - 30)
        elif d < 34:
            blit_c(c, team(look, r, d * .4), X + 34 + d * 8, y - d * 5 + d * d * .32)
            burst(c, X + 18, y, d, SUN, .9 if fl < 7 else 1.8, fl)
    if q <= .55 or k == 7:
        d = (t % B) if t < 8 * B else 99
        x, y = X + 6 - max(0, 1 - d / 5) * 40, 212
        x -= 30 * ease((d - 5) / 8)
    else:
        a = (q - .55) / .45
        x, y = X - 24 - 10 * a, 212 + (cam - pos * FH) - math.sin(a * math.pi) * 26
        y = 212 - math.sin(a * math.pi) * 26
    blit_c(c, ball(17, PAL['ember'], SUN, t * .25), x, y)
    slam(c, 'EIGHT', 58, 112, 88, t - 8, [SUN])
    slam(c, 'RIVALS', 58, 112, 140, t - 18, [CHALK])
    n = small(f'FLOOR {k + 1}/8', CHALK, 2)
    blit_c(c, n, 112, 192)
    return shake(c, t % B if t < 8 * B else 99, 2 if k < 7 else 6)


H_VS = [Hit('street-chase', 2 * B, col=PAL['ember']), Hit('golf-top', 4 * B, col=PAL['tide'])]


def versus(t):
    a, b = H_VS[0].draw(t), H_VS[1].draw(t)
    a, b = np.roll(a, -100, 1), np.roll(b, 90, 1)
    q = out_back(t / 16, .9)
    x = W / 2 + (YY - H / 2) * -.35
    c = np.where((XX < x)[..., None], a, b).copy()
    c[(XX < x) & (XX > x - 260 * (1 - q))] = PAL['ember']
    c[(XX >= x) & (XX < x + 260 * (1 - q))] = PAL['tide']
    for w, col in ((6, INK), (3, CHALK)):
        c[np.abs(XX - x) < w] = col
    if t > 20:
        z = 1 + max(0, 1 - (t - 20) / 7) * 2
        ls, w = letters('VS', 74, [SUN, PAL['cherry']])
        cv = np.zeros((130, 160, 4), np.uint8)
        for s, lx, ly in ls:
            hh, ww = min(s.shape[0], 124), min(s.shape[1], 158 - int(lx + 14))
            r = cv[4:4 + hh, int(lx + 14):int(lx + 14) + ww]
            m = s[:hh, :ww, 3] > 0
            r[m] = s[:hh, :ww][m]
        ys, xs = np.where(cv[..., 3] > 0)
        cv = cv[ys.min():ys.max() + 1, xs.min():xs.max() + 1]
        burst(c, W / 2, H / 2, t - 24, SUN, 1.5, 2)
        blit_c(c, scale(cv, z), W / 2, H / 2)
    for s, x0, col in (('YOU', 60, 'ember'), ('A FRIEND', W - 84, 'tide')):
        p = plate(s, PAL[col], 2)
        blit_c(c, p, x0, H - 26 + (1 - out_back((t - 30) / 10)) * 60)
    return c


QUICK = [('gravel-low', 0), ('beach-orbit', 0), ('beach-low', 6), ('street-low', 4), ('golf-top', 0), ('lawn-orbit', 0), ('desk-chase', 4), ('desk-low', 0)]


def quick(i):
    n, _ = QUICK[i]
    h = Hit(n, 3, pre=1, post=.6, stop=5, col=RAINBOW[i % 6], big=1.2)
    return h


def flashes(t):
    i = min(7, t // B)
    c = quick(i).draw(t - i * B)
    return c


WORDS = [('KNUCKLE DOWN.', 0, 'ember'), ("KNOCK 'EM OUT.", 60, 'jade'), ('KEEP WHAT YOU WIN.', 120, 'tide')]


def words(t):
    i = 2 if t >= 120 else 1 if t >= 60 else 0
    txt, at, col = WORDS[i]
    d = t - at
    c = rays(t * (1 if i % 2 else -1), PAL[col], mix(PAL[col], INK, .25), n=10 + i * 3, speed=.03)
    if d < 10:                                # each lands from the last one's colour
        prev = PAL[WORDS[i - 1][2]] if i else INK
        c[np.hypot(XX - W / 2, YY - H / 2) > d / 10 * 300] = prev
    slam(c, txt, 60 if i < 2 else 48, W / 2, H / 2 + 6, d - 2, [CHALK if i < 2 else SUN], stagger=1)
    if i == 2 and d > 44:                     # the pixels swell into the last hit
        c = mosaic(c, [2, 3, 4, 6, 10, 15, 30][min(6, (d - 44) // 4)])
    return c


def end(t):
    c = rays(t, PAL['nova'], mix(PAL['nova'], INK, .28), W / 2, 100, speed=.008)
    burst(c, W / 2, 100, t, SUN, 2.6, 4)
    for i in range(13):
        d = t - 10 - i * 3
        x = 36 + i * 34
        if d < -14:
            continue
        y = 232
        if d < 0:
            y = 232 - d * d * 1.3
        else:                                 # each hops on its own beat afterwards
            q = ((t - i * 6) % (4 * B)) / 20
            y = 232 - (math.sin(q * math.pi) * 16 if q < 1 and t > 60 else 0)
        blit_c(c, team(i, 15, i + t * .02), x, y)
    logo_slam(c, t, 96)
    if t > 30:
        blit_c(c, plate("KNUCKLE DOWN. KNOCK 'EM OUT. KEEP WHAT YOU WIN.", PAL['ember']), W / 2, 178 + (1 - out_back((t - 30) / 12)) * 130)
    return shake(c, t - 6, 7)


# (bar, scene, transition into it, its index)
SCENES = [(0, open_marble, None), (1, open_hit, 'shutter'), (2.75, title, 'smash'),
          (4, field(0), 'roll'), (5, field(1), 'tiles'), (6, field(2), 'curtain'), (7, field(3), 'iris'), (8, field(4), 'shutter'), (9, field(5), 'checker'), (10, field(6), 'roll'), (11, seven, 'mosaic'),
          (12, keep, 'curtain'), (14, race(0), 'roll'), (16, race(1), 'checker'), (18, race(2), 'shutter'),
          (20, spin(0), 'iris'), (21, spin(1), 'tiles'), (22, spin(2), 'tiles'), (23, wall, 'curtain'),
          (24, tower, 'smash'), (26, versus, 'smash'), (28, flashes, 'mosaic'), (30, words, 'iris'), (32, end, None)]


def frame(n):
    i = max(k for k, s in enumerate(SCENES) if s[0] * BAR <= n)
    bar, f, tr = SCENES[i]
    t = n - int(bar * BAR)
    c = f(t)
    if tr:
        fn, d = TRANS[tr]
        if t < d:
            pb, pf, _ = SCENES[i - 1]
            a = pf(n - int(pb * BAR))
            p = (t + 1) / (d + 1)
            c = fn(a, c, p, i, take('desk-low').hit[2], take('desk-low').hit[3]) if tr == 'smash' and i == 2 else fn(a, c, p, i)
    return c


def sound(path):
    s = music.compose()
    fx = music.Fx(s, SFX)
    ev = H_OPEN.sounds(BAR, 170)
    ev += [(BAR * 2, 'crack', 1.0), (BAR * 2, 'boom', 1.0), (BAR * 3 + 6, 'boom', 1.1), (BAR * 3 + 6, 'clack', 200, 0)]
    for i, h in enumerate(F_HITS):
        ev += h.sounds((4 + i) * BAR, 96)
    ev += H_KEEP.sounds(12 * BAR, 60) + [(12 * BAR + d, 'plink', i) for i, d in enumerate(DROP)]
    ev += [(14 * BAR, 'rumble', 6 * BAR, .1)]
    for i in range(3):
        for e in take('race-' + 'abc'[i]).ev:
            w = e[1] - RACE[i] * 60
            if 0 <= w < 192:
                b = (14 + 2 * i) * BAR + w
                if e[0] in ('race-boost', 'race-jump'):
                    ev.append((b, 'whoosh', 36, .34))
                elif e[0] == 'race-land':
                    ev += [(b, 'boom', .7), (b, 'clack', 120, 0)]
                elif e[0].startswith('race-path') and 'main' not in e[0]:
                    ev.append((b, 'whoosh', 36, .34))
                elif e[0].startswith('race-star'):
                    ev.append((b, 'plink', 6))
                elif e[0] == 'race-checkpoint':
                    ev += [(b, 'plink', 3), (b + 5, 'plink', 7)]
    ev += [((20 + i) * BAR + 12 + j * 10, 'plink', 2 * i + j + 3) for i in range(3) for j in range(3)]
    ev += [(24 * BAR + k * B, 'clack', 190, .3) for k in range(8)] + [(24 * BAR + 7 * B, 'boom', .9)]
    ev += H_VS[0].sounds(26 * BAR, 192)[:12] + H_VS[1].sounds(26 * BAR, 192)[:12] + [(26 * BAR + 22, 'crack', .7)]
    ev += [((28 * BAR + i * B) + 3, 'clack', 190, (-1) ** i * .6) for i in range(8)]
    ev += [(30 * BAR + w[1] + 2, 'boom', .8) for w in WORDS] + [(32 * BAR, 'boom', 1.3), (32 * BAR + 6, 'crack', 1.0)]
    ev += [(32 * BAR + 10 + i * 3, 'clack', 45, i / 6 - 1) for i in range(13)]
    for bar, _, tr in SCENES:
        if tr in ('roll', 'curtain'):
            ev.append((bar * BAR - 2, 'rumble', 34, .3))
        elif tr == 'smash':
            ev.append((bar * BAR, 'crack', .8))
        elif tr:
            ev.append((bar * BAR - 6, 'whoosh', 26, .2))
    for e in ev:
        getattr(fx, e[1])(e[0] / B, *e[2:])
    music.master(s, path, BARS * 4)


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def main():
    cv2.setNumThreads(1)
    if arg('--sheet'):
        step = int(arg('--step', 48))
        ns = list(range(int(float(arg('--from', 0)) * BAR), int(float(arg('--to', BARS)) * BAR), step))
        with Pool(8) as p:
            fs = p.map(frame, ns)
        fs += [np.zeros_like(fs[0])] * (-len(fs) % 5)
        Image.fromarray(np.vstack([np.hstack(fs[i:i + 5]) for i in range(0, len(fs), 5)])).save(arg('--sheet'))
        return
    mp4 = sys.argv[2]
    wav = mp4 + '.wav'
    sound(wav)
    subprocess.run('ffmpeg -v error -f lavfi -i color=black:s=256x256:d=0.1 -c:v h264_nvenc -f null -', shell=True, check=True)      # NVENC or nothing
    cmd = ['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{W}x{H}', '-r', '60', '-i', '-', '-i', wav,
           '-vf', 'scale=1920:1080:flags=neighbor:out_color_matrix=bt709:out_range=tv,format=yuv420p', '-c:v', 'h264_nvenc', '-preset', 'p7', '-tune', 'hq', '-rc', 'vbr', '-cq', '16', '-b:v', '16M', '-maxrate', '30M', '-bufsize', '40M', '-profile:v', 'high',
           '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-c:a', 'aac', '-b:a', '192k', '-shortest', '-movflags', '+faststart', mp4]
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    with Pool(10) as pool:
        for c in pool.imap(frame, range(N), chunksize=8):
            p.stdin.write(c.tobytes())
    p.stdin.close()
    sys.exit(p.wait())


if __name__ == '__main__':
    main()
