"""The trailer's chiptune: two pulse leads, a triangle bass and noise drums, written here note by note
(150 BPM, so a beat is exactly 24 frames at 60 fps), plus the sound effects the edit asks for.
The glass clacks are the game's own recordings (Kenney, CC0)."""
import glob, os
import numpy as np
import soundfile as sf
from scipy.signal import butter, lfilter, resample_poly

SR, BPM = 48000, 150
BEAT = 60 / BPM
NOTE = {n: i for i, n in enumerate(['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'])}


def hz(n, tr=0):
    return 440 * 2 ** ((NOTE[n[:-1]] + 12 * (int(n[-1]) + 1) + tr - 69) / 12)


CH = {'C': 'C E G C', 'G': 'G B D G', 'Am': 'A C E A', 'F': 'F A C F', 'Dm': 'D F A D', 'Em': 'E G B E', 'E': 'E G# B E', 'D': 'D F# A D', 'A': 'A C# E A', 'Bm': 'B D F# B'}


def chord(name, octave):
    out, o, last = [], octave, -1
    for n in CH[name].split():
        if NOTE[n] <= last:
            o += 1
        last = NOTE[n]
        out.append(f'{n}{o}')
    return out


class Song:
    def __init__(self, beats):
        n = int((beats * BEAT + 1.5) * SR)
        self.bus = {k: np.zeros((n, 2)) for k in ('lead', 'arp', 'bass', 'drum', 'fx')}
        self.rng = np.random.RandomState(3)

    def put(self, bus, beat, x, gain=1.0, pan=0.0):
        i = int(round(beat * BEAT * SR))
        b = self.bus[bus]
        if i < 0:
            x, i = x[-i:], 0
        x = x[:max(0, len(b) - i)]
        b[i:i + len(x), 0] += x * gain * min(1, 1 - pan)
        b[i:i + len(x), 1] += x * gain * min(1, 1 + pan)

    def tone(self, f, beats, wave='pulse', duty=.25, a=.004, d=.18, s=.55, r=.03, vib=0.0, slide=0.0):
        n = int(beats * BEAT * SR)
        t = np.arange(n) / SR
        ff = f * 2 ** ((slide * np.exp(-t * 30) + vib * np.sin(2 * np.pi * 6 * t) * np.clip(t * 5 - .6, 0, 1)) / 12)
        ph = np.cumsum(ff) / SR % 1
        if wave == 'tri':   # the 4-bit staircase triangle
            x = np.round((4 * np.abs(ph - .5) - 1) * 7.5) / 7.5
        else:
            x = np.where(ph < duty, 1.0, -1.0) + (1 - 2 * duty)
        env = np.minimum(1, t / a) * (s + (1 - s) * np.exp(-t / d)) * np.clip((n / SR - t) / r, 0, 1)
        return x * env

    def noise(self, sec, rate=1, decay=.05):
        n = int(sec * SR)
        x = np.repeat(self.rng.choice([-1.0, 1.0], n // rate + 1), rate)[:n]
        return x * np.exp(-np.arange(n) / SR / decay)

    # drums
    def kick(self, b, g=1.0):
        t = np.arange(int(.22 * SR)) / SR
        self.put('drum', b, np.sin(2 * np.pi * (48 * t + 5.2 * (1 - np.exp(-t * 34)))) * np.exp(-t * 15), .95 * g)

    def snare(self, b, g=1.0):
        t = np.arange(int(.16 * SR)) / SR
        self.put('drum', b, self.noise(.16, 3, .055) * .5 + np.sin(2 * np.pi * 190 * t) * np.exp(-t * 28) * .5, .62 * g)

    def hat(self, b, g=1.0, open_=False):
        self.put('drum', b, self.noise(.12 if open_ else .035, 1, .05 if open_ else .012), .15 * g, .25)

    def crash(self, b, g=1.0):
        self.put('drum', b, self.noise(1.3, 2, .34), .32 * g)

    def beat(self, bar, fill=False, half=False):
        b = bar * 4
        if half:
            self.kick(b), self.snare(b + 2), self.kick(b + 2.75, .7)
        else:
            for k in (0, 1.5, 2):
                self.kick(b + k)
            for k in (1, 3):
                self.snare(b + k)
        for k in range(8):
            self.hat(b + k / 2, 1 if k % 2 else .6, k % 4 == 3)
        if fill:
            for k in range(4):
                self.snare(b + 3 + k / 4, .55 + .15 * k)

    def bass(self, bar, ch, tr=0, pat=(0, 0, 1, 0, 0, 1, 0, 1)):
        root = CH[ch].split()[0]
        for k, up in enumerate(pat):
            self.put('bass', bar * 4 + k / 2, self.tone(hz(f'{root}{3 if up else 2}', tr), .46, 'tri', s=.85), .5)

    def arp(self, bar, ch, tr=0, octave=5, g=.12, duty=.125, beats=4):
        ns = chord(ch, octave)
        for k in range(beats * 4):
            self.put('arp', bar * 4 + k / 4, self.tone(hz(ns[[0, 1, 2, 3, 2, 1][k % 6]], tr), .23, duty=duty, d=.07, s=.25), g, -.35 if k % 2 else .35)

    def tune(self, beat, notes, tr=0, g=.24, duty=.25, echo=True):
        """'G5:1 E5:.5 -:.5'"""
        for tok in notes.split():
            n, l = tok.split(':')
            l = float(l)
            if n != '-':
                x = self.tone(hz(n, tr), l * .94, duty=duty, vib=.22 if l >= 1 else 0, slide=-.6)
                self.put('lead', beat, x, g)
                if echo:
                    self.put('lead', beat + .75, x, g * .26, .5)
            beat += l


def compose():
    s = Song(34 * 4 + 2)
    # Bars 0-2: one marble. A pulse, an arp that opens up, a riser into the hit.
    for b in range(7):
        s.kick(b, .5 + b * .06)
    for bar, ch in ((0, 'Am'), (1, 'F')):
        s.arp(bar, ch, octave=4, g=.06 + .05 * bar)
    s.tune(0, 'A4:1.5 C5:.5 E5:2 F5:1.5 E5:.5 C5:1', g=.14)
    n = int(3.5 * BEAT * SR)
    t = np.arange(n) / n
    s.put('fx', 4, s.noise(3.5 * BEAT, 2, 99) * t ** 3, .22)
    # Bar 2: the hit, then nothing but its ring; bar 3: the name lands.
    s.crash(8, 1.2), s.kick(8, 1.3)
    for k in range(6):
        s.snare(10.5 + k / 4, .3 + .13 * k)
    for k, nt in enumerate(('C5', 'E5', 'G5')):
        s.put('lead', 12, s.tone(hz(nt), 1.4, duty=.5, d=.4), .15)
    s.crash(12), s.kick(12, 1.2)
    s.tune(13.5, 'G5:.5 C6:.5 B5:.5 G5:.5 A5:.5', g=.2)
    # Bars 4-12: the seven fields.
    prog = ['C', 'G', 'Am', 'F', 'C', 'G', 'F', 'G']
    mel = ['E5:.75 G5:.75 C6:1 B5:.5 G5:1', 'D5:.75 G5:.75 B5:1 A5:.5 G5:1', 'C5:.75 E5:.75 A5:1 G5:.5 E5:1', 'F5:.5 A5:.5 C6:.5 A5:.5 G5:1 F5:1',
           'E5:.75 G5:.75 C6:1 D6:.5 E6:1', 'D6:.75 B5:.75 G5:1 A5:.5 B5:1', 'C6:.5 A5:.5 F5:.5 A5:.5 C6:.5 D6:.5 C6:1', 'B5:.5 G5:.5 D5:.5 G5:.5 B5:1 D6:1']
    s.crash(16)
    for i in range(8):
        s.beat(4 + i, fill=i in (3, 7)), s.bass(4 + i, prog[i]), s.arp(4 + i, prog[i], g=.07)
        s.tune(16 + i * 4, mel[i])
    # Bars 12-14: thirteen marbles drop in the tray (the plinks are the edit's), light under them.
    for i, ch in enumerate(('F', 'G')):
        s.beat(12 + i, half=True, fill=i == 1), s.arp(12 + i, ch, octave=4, g=.09)
        s.bass(12 + i, ch, pat=(0, 0, 0, 0, 0, 0, 0, 0))
    # Bars 14-20: Marble Mountain, minor and driving.
    prog = ['Am', 'F', 'C', 'G', 'Am', 'E']
    mel = ['A5:.5 A5:.25 C6:.25 E6:1 D6:.5 C6:.5 B5:.5 A5:.5', 'F5:.5 A5:.5 C6:1 A5:.5 C6:.5 F6:1', 'E6:.5 D6:.5 C6:.5 G5:.5 E6:1 D6:1', 'D6:.5 B5:.5 G5:.5 B5:.5 D6:1 G6:1',
           'A5:.5 A5:.25 C6:.25 E6:1 D6:.5 C6:.5 B5:.5 A5:.5', 'G#5:.5 B5:.5 E6:1 D6:.5 B5:.5 G#5:1']
    s.crash(56)
    for i in range(6):
        s.beat(14 + i, fill=i == 5), s.bass(14 + i, prog[i], pat=(0, 1, 0, 1, 0, 1, 0, 1)), s.arp(14 + i, prog[i], g=.09)
        for k in range(4):
            s.kick(56 + i * 4 + k, .6)
        s.tune(56 + i * 4, mel[i], g=.25, duty=.125)
    # Bars 20-24: marbles up close. Half time, bells.
    s.crash(80)
    for i, ch in enumerate(('F', 'C', 'Dm', 'G')):
        s.beat(20 + i, half=True), s.arp(20 + i, ch, octave=6, g=.055, duty=.5), s.bass(20 + i, ch, pat=(0, 0, 0, 1, 0, 0, 1, 0))
    s.tune(80, 'A5:1.5 C6:.5 F6:2 E6:1.5 C6:.5 G5:2 F5:1.5 A5:.5 D6:2 B5:1 D6:1 G6:2', g=.2, duty=.5)
    # Bars 24-26: up the tower, a step a beat.
    for k, nt in enumerate(('A4', 'B4', 'C5', 'D5', 'E5', 'F5', 'G#5', 'A5')):
        for j in range(4):
            s.put('lead', 96 + k + j / 4, s.tone(hz(nt, [0, 7, 12, 7][j]), .22, duty=.25, d=.06, s=.3), .17)
        s.put('bass', 96 + k, s.tone(hz(nt, -24), .9, 'tri', s=.9), .5)
        s.kick(96 + k), s.snare(96.5 + k, .35)
    # Bars 26-28: two players, call and answer.
    s.crash(104)
    for i, ch in enumerate(('F', 'G')):
        s.beat(26 + i, fill=i == 1), s.bass(26 + i, ch)
        r = 104 + i * 4
        s.tune(r, 'C6:.5 A5:.5 F5:.5 -:.5' if i == 0 else 'D6:.5 B5:.5 G5:.5 -:.5', g=.25, duty=.125, echo=False)
        s.tune(r + 2, 'A4:.5 C5:.5 F5:.5 -:.5' if i == 0 else 'B4:.5 D5:.5 G5:.5 -:.5', g=.28, duty=.5, echo=False)
    # Bars 28-32: everything, a tone up.
    prog, mel = ['C', 'G', 'Am', 'F'], ['E6:.75 G6:.75 E6:.5 C6:.5 D6:.5 E6:1', 'D6:.75 B5:.75 G5:.5 B5:.5 D6:.5 G6:1', 'C6:.75 E6:.75 A6:.5 G6:.5 E6:.5 C6:1', 'A5:.5 C6:.5 F6:.5 A6:.5 G6:.5 F6:.5 E6:.5 D6:.5']
    s.crash(112)
    for i in range(4):
        s.beat(28 + i, fill=i == 3), s.bass(28 + i, prog[i], 2, pat=(0, 1, 0, 1, 0, 1, 0, 1)), s.arp(28 + i, prog[i], 2, g=.09)
        s.tune(112 + i * 4, mel[i], 2, g=.25)
        s.tune(112 + i * 4, mel[i], 2 - 12, g=.1, duty=.5, echo=False)
    # Bar 32: home.
    s.crash(128, 1.3), s.kick(128, 1.3)
    for nt in ('D3', 'D5', 'F#5', 'A5', 'D6'):
        s.put('lead', 128, s.tone(hz(nt), 5, duty=.5, d=.9, s=.25, r=.6), .13)
    s.put('bass', 128, s.tone(hz('D2'), 4, 'tri', d=1, s=.4, r=.5), .5)
    s.tune(129, 'A5:.5 D6:.5 F#6:.5 A6:.5 D7:2.5', g=.17)
    return s


class Fx:
    """Sound effects at beats: the game's clacks, and small synth ones."""
    def __init__(self, song, sfx_dir):
        self.s, self.n = song, 0
        self.bank = {}
        for kind in ('impactGlass_heavy', 'impactGlass_medium', 'impactGlass_light', 'impactWood_medium', 'impactPlate_light', 'impactMining'):
            v = []
            for p in sorted(glob.glob(os.path.join(sfx_dir, kind + '_*.ogg'))):
                x, sr = sf.read(p, always_2d=True)
                v.append(resample_poly(x.mean(1), SR, sr))
            self.bank[kind] = v

    def clack(self, beat, strength, pan=0.0):
        kind = 'impactGlass_heavy' if strength > 130 else 'impactGlass_medium' if strength > 60 else 'impactGlass_light'
        v = self.bank[kind]
        self.n += 1
        self.s.put('fx', beat, v[self.n % len(v)], .25 + min(1.1, strength / 150), pan * .5)

    def crack(self, beat, g=.9):
        self.n += 1
        self.s.put('fx', beat, self.bank['impactMining'][self.n % 5], g)

    def boom(self, beat, g=1.0):
        t = np.arange(int(.7 * SR)) / SR
        self.s.put('fx', beat, np.sin(2 * np.pi * (34 * t + 7 * (1 - np.exp(-t * 14)))) * np.exp(-t * 5.5), g)
        self.s.put('fx', beat, self.s.noise(.5, 7, .1), .28 * g)

    def whoosh(self, beat, frames, g=.22, down=False):
        n = int(frames / 60 * SR)
        t = np.arange(n) / n
        x, out, z = self.s.rng.uniform(-1, 1, n), np.zeros(n), np.zeros(2)
        for i in range(0, n, 480):     # a noise band that sweeps
            k = t[i] if not down else 1 - t[i]
            f = 300 * 14 ** k
            b, a = butter(1, [f * .7 / (SR / 2), min(.95, f * 1.4 / (SR / 2))], 'band')
            out[i:i + 480], z = lfilter(b, a, x[i:i + 480], zi=z)
        self.s.put('fx', beat, np.round(out * 12) / 12 * np.sin(np.pi * t), g * 3)

    def rumble(self, beat, frames, g=.2):
        n = int(frames / 60 * SR)
        t = np.arange(n) / n
        self.s.put('fx', beat, self.s.noise(frames / 60, 24, 99)[:n] * np.sin(np.pi * t) ** .7, g)

    def plink(self, beat, i):
        pent = [0, 2, 4, 7, 9]
        semi = pent[i % 5] + 12 * (i // 5)
        self.s.put('fx', beat, self.s.tone(hz('F5', semi), .5, duty=.5, d=.07, s=0.02), .22)
        self.s.put('fx', beat, self.bank['impactGlass_light'][i % 5], .5)

    def tick(self, beat, g=.1):
        self.s.put('fx', beat, self.s.tone(1900, .05, duty=.5), g)


def master(song, path, beats):
    """Duck the tune a little under the effects, glue, and set the level by one gain."""
    b = song.bus
    fx = np.abs(b['fx']).max(1)
    k = int(.09 * SR)
    env = lfilter([1 / k], [1, -(1 - 1 / k)], np.maximum(fx, np.concatenate([fx[k:], np.zeros(k)])))
    duck = 1 / (1 + 1.4 * np.clip(env, 0, 1))
    mus = (b['lead'] + b['arp']) * .85 + b['bass'] + b['drum'] * .8
    x = mus * duck[:, None] * .8 + b['fx'] * .85
    B, A = butter(1, 9500 / (SR / 2))
    x = lfilter(B, A, x, axis=0)
    x = np.tanh(x * 1.15) * .62      # about -14 LUFS
    n = int(beats * BEAT * SR)
    x = x[:n]
    f = int(.5 * SR)
    x[-f:] *= np.linspace(1, 0, f)[:, None]
    sf.write(path, x, SR, subtype='PCM_16')


if __name__ == '__main__':
    import sys
    master(compose(), sys.argv[1], 34 * 4)
