"""Takes to pixel art: each frame to 480x270, then to that take's own 40 colours with ordered
dithering (one palette per take, so nothing flickers). OUT/TAKE/frames -> OUT/TAKE/pix.npy.
    prep.py OUT [take ...]"""
import glob, os, sys
from multiprocessing import Pool
import cv2
import numpy as np
from pixelkit import BAY, CHALK, H, INK, W

COLOURS = int(os.environ.get('COLOURS', 40))


# The race runs in haze and full sun, and glass close up is pale: more colour and contrast there.
GRADE = {**{f'race-{k}': (1.7, 1.22, 116) for k in 'abc'}, **{f'spin-{k}': (1.32, 1.2, 122) for k in 'abc'}}


def small(p, grade=(1.18, 1.08, 134)):
    im = cv2.imread(p)[..., ::-1]
    s = cv2.resize(im, (W, H), interpolation=cv2.INTER_AREA).astype(np.float32)
    s = s + .55 * (s - cv2.GaussianBlur(s, (0, 0), 1.1))      # keep the ink lines
    g = s.mean(2, keepdims=True)
    s = g + (s - g) * grade[0]
    return np.clip((s - 128) * grade[1] + grade[2], 0, 255).astype(np.uint8)


def lab(x):
    return cv2.cvtColor(x.reshape(-1, 1, 3).astype(np.float32) / 255, cv2.COLOR_RGB2LAB).reshape(-1, 3)


def table(sample):
    cv2.setRNGSeed(4)
    crit = (cv2.TERM_CRITERIA_EPS + cv2.TERM_CRITERIA_MAX_ITER, 40, .2)
    _, _, c = cv2.kmeans(lab(sample), COLOURS - 2, None, crit, 3, cv2.KMEANS_PP_CENTERS)
    pal = np.clip(cv2.cvtColor(c.reshape(-1, 1, 3), cv2.COLOR_LAB2RGB).reshape(-1, 3) * 255, 0, 255)
    pal = np.vstack([pal, INK, CHALK]).astype(np.uint8)
    g = np.stack(np.meshgrid(*[np.arange(32) * 8 + 4] * 3, indexing='ij'), -1).reshape(-1, 3).astype(np.uint8)
    d = ((lab(g)[:, None] - lab(pal)[None]) ** 2).sum(2)
    return pal[d.argmin(1)].reshape(32, 32, 32, 3)


def run(d):
    fs = sorted(glob.glob(d + '/frames/*.png'))
    gr = GRADE.get(os.path.basename(d), (1.18, 1.08, 134))
    xs = [small(f, gr) for f in fs[::max(1, len(fs) // 12)]]
    px = np.concatenate([x.reshape(-1, 3) for x in xs])
    sat = px.max(1).astype(int) - px.min(1)
    rng = np.random.RandomState(1)
    pick = np.concatenate([rng.choice(len(px), 30000), rng.choice(np.where(sat > np.percentile(sat, 85))[0], 16000)])   # marbles are few pixels but matter most
    t = table(px[pick])
    out = np.lib.format.open_memmap(d + '/pix.npy', 'w+', np.uint8, (len(fs), H, W, 3))
    off = ((BAY - .5) * 13)[..., None]
    for i, f in enumerate(fs):
        s = np.clip(small(f, gr) + off, 0, 255).astype(np.uint8) >> 3
        out[i] = t[s[..., 0], s[..., 1], s[..., 2]]
    out.flush()
    print(os.path.basename(d), len(fs), flush=True)


if __name__ == '__main__':
    cv2.setNumThreads(1)
    out, *names = sys.argv[1:]
    ds = [os.path.join(out, n) for n in names] if names else [os.path.dirname(p) for p in sorted(glob.glob(out + '/*/frames'))]
    with Pool(6) as p:
        p.map(run, ds, chunksize=1)
