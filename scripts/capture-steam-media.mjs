// Steam store media from the real game: 1920x1080 screenshots and short, smooth clips for the
// description (Steam: animations 12 s or shorter). Clips are recorded frame by frame on a virtual
// clock, so they play at a true 30 fps however slowly the machine renders (software WebGL included).
//   npx vite build && node scripts/capture-steam-media.mjs        (CHROME_PATH, OUT_DIR optional)
// Writes OUT_DIR/shots/*.png and OUT_DIR/clips/<name>/*.png (frames); scripts/encode-clips.sh or
// ffmpeg turns the frames into MP4/WebP.
import { preview } from 'vite';
import puppeteer from 'puppeteer-core';
import { mkdirSync } from 'node:fs';

const CHROME = process.env.CHROME_PATH ?? (process.platform === 'win32' ? 'C:/Program Files/Google/Chrome/Application/chrome.exe' : '/usr/bin/google-chrome');
const OUT = process.env.OUT_DIR ?? 'e2e-out/steam-media';
const ONLY = process.env.ONLY?.split(',');
const FPS = 30;
mkdirSync(`${OUT}/shots`, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const server = await preview({ preview: { port: 4186, strictPort: true, host: '127.0.0.1' }, logLevel: 'error' });
const browser = await puppeteer.launch({
  executablePath: CHROME,
  headless: true,
  protocolTimeout: 1200000,
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--autoplay-policy=no-user-gesture-required', `--user-data-dir=${OUT}/profile`],
});

/** A clock the page runs on once `__vt.freeze()` is called: time moves only when we step it. */
function virtualClock() {
  const realNow = performance.now.bind(performance);
  const realDateNow = Date.now;
  const realRaf = window.requestAnimationFrame.bind(window);
  const realCaf = window.cancelAnimationFrame.bind(window);
  const realSetTimeout = window.setTimeout.bind(window);
  const realClearTimeout = window.clearTimeout.bind(window);
  const realSetInterval = window.setInterval.bind(window);
  const realClearInterval = window.clearInterval.bind(window);
  let frozen = false, vNow = 0, dateBase = 0, nextId = 1e6;
  let rafs = new Map();
  const timers = new Map();
  const vt = {
    freeze() {
      vNow = realNow();
      dateBase = realDateNow() - vNow;
      frozen = true;
    },
    step(ms) {
      const target = vNow + ms;
      // Timers due inside the step fire in order, at their own time.
      for (;;) {
        let due = null;
        for (const [id, t] of timers) if (t.at <= target && (!due || t.at < due[1].at)) due = [id, t];
        if (!due) break;
        const [id, t] = due;
        vNow = Math.max(vNow, t.at);
        if (t.every) t.at += t.every; else timers.delete(id);
        try { t.fn(...t.args); } catch (e) { console.error(e); }
      }
      vNow = target;
      const list = rafs;
      rafs = new Map();
      for (const fn of list.values()) { try { fn(vNow); } catch (e) { console.error(e); } }
    },
  };
  window.__vt = vt;
  performance.now = () => (frozen ? vNow : realNow());
  Date.now = () => (frozen ? Math.floor(dateBase + vNow) : realDateNow());
  window.requestAnimationFrame = (fn) => {
    if (!frozen) return realRaf(fn);
    const id = nextId++;
    rafs.set(id, fn);
    return id;
  };
  window.cancelAnimationFrame = (id) => { rafs.delete(id); realCaf(id); };
  window.setTimeout = (fn, ms = 0, ...args) => {
    if (!frozen || typeof fn !== 'function') return realSetTimeout(fn, ms, ...args);
    const id = nextId++;
    timers.set(id, { at: vNow + Math.max(0, ms), fn, args });
    return id;
  };
  window.clearTimeout = (id) => { timers.delete(id); realClearTimeout(id); };
  window.setInterval = (fn, ms = 0, ...args) => {
    if (!frozen || typeof fn !== 'function') return realSetInterval(fn, ms, ...args);
    const id = nextId++;
    timers.set(id, { at: vNow + Math.max(1, ms), every: Math.max(1, ms), fn, args });
    return id;
  };
  window.clearInterval = (id) => { timers.delete(id); realClearInterval(id); };
}

/**
 * LOCAL_FONTS=<dir>: answer the Google Fonts requests from local woff2 files (a machine with no route to
 * fonts.googleapis.com otherwise shoots the menu in fallback fonts). The dir holds
 * bricolage-grotesque.woff2 (variable), manrope-<weight>.woff2 and permanent-marker.woff2.
 */
async function localFonts(page) {
  const dir = process.env.LOCAL_FONTS;
  if (!dir) return;
  const { readFileSync, existsSync } = await import('node:fs');
  const face = (family, file, weight = '400') => existsSync(`${dir}/${file}`) ? `@font-face{font-family:'${family}';font-weight:${weight};font-display:swap;src:url(https://fonts.gstatic.com/local/${file}) format('woff2')}` : '';
  const css = [face('Bricolage Grotesque', 'bricolage-grotesque.woff2', '200 800'), ...[500, 600, 700, 800].map((w) => face('Manrope', `manrope-${w}.woff2`, String(w))), face('Permanent Marker', 'permanent-marker.woff2')].join('\n');
  await page.setRequestInterception(true);
  page.on('request', (req) => {
    const url = req.url();
    if (url.startsWith('https://fonts.googleapis.com/')) return req.respond({ status: 200, contentType: 'text/css', headers: { 'Access-Control-Allow-Origin': '*' }, body: css });
    if (url.startsWith('https://fonts.gstatic.com/local/')) return req.respond({ status: 200, contentType: 'font/woff2', headers: { 'Access-Control-Allow-Origin': '*' }, body: readFileSync(`${dir}/${url.split('/').pop()}`) });
    return req.continue();
  });
}

async function open({ width = 1280, height = 720, scale = 1.5 } = {}) {
  const page = await browser.newPage();
  await localFonts(page);
  page.on('pageerror', (e) => console.error('pageerror', e.message));
  await page.setViewport({ width, height, deviceScaleFactor: scale });
  await page.evaluateOnNewDocument(virtualClock);
  await page.evaluateOnNewDocument(() => {
    localStorage.setItem('ringer3d.settings.v1', JSON.stringify({ quality: 'high', playerName: 'You' }));
    localStorage.setItem('ringer3d.hinted', '1');
  });
  await page.goto('http://127.0.0.1:4186/', { waitUntil: 'load', timeout: 180000 });
  await sleep(8000);
  return page;
}

const press = (page, t) =>
  page.evaluate((t) => {
    const all = [...document.querySelectorAll('button')].filter((x) => !x.disabled && x.getClientRects().length);
    const b = all.find((x) => x.getAttribute('aria-label') === t || x.querySelector('h3')?.textContent?.trim() === t || x.textContent?.trim().startsWith(t));
    b?.click();
    return !!b;
  }, t);

async function match(page, field) {
  await press(page, 'Quick match');
  await sleep(1500);
  await press(page, 'Field & map');
  await sleep(1500);
  await page.evaluate((f) => [...document.querySelectorAll('.arena-card')].find((c) => c.textContent.includes(f))?.click(), field);
  await sleep(1000);
  await press(page, 'Done');
  await sleep(1000);
  await press(page, 'Play');
  await sleep(12000);
}

/** A recorder: every `frame()` advances the page one frame and saves it. */
function recorder(page, name) {
  const dir = `${OUT}/clips/${name}`;
  mkdirSync(dir, { recursive: true });
  let n = 0;
  return {
    async start() { await page.evaluate(() => window.__vt.freeze()); },
    async frames(count) {
      for (let i = 0; i < count; i++) {
        await page.evaluate((ms) => window.__vt.step(ms), 1000 / FPS);
        await page.screenshot({ path: `${dir}/${String(n++).padStart(4, '0')}.png` });
      }
    },
    /** Advance without saving (for long settles). */
    async skip(count) {
      for (let i = 0; i < count; i++) await page.evaluate((ms) => window.__vt.step(ms), 1000 / FPS);
    },
  };
}

/** One shot, played as a player does: aim, charge, let go, watch it roll. */
async function shotClip(page, name, { aimKey = 'ArrowLeft', aimFrames = 8, chargeFrames = 22, rollFrames = 190, lead = 18 } = {}) {
  const rec = recorder(page, name);
  await rec.start();
  await rec.frames(lead);
  await page.keyboard.down(aimKey);
  await rec.frames(aimFrames);
  await page.keyboard.up(aimKey);
  await rec.frames(10);
  await page.keyboard.down('Space');
  await rec.frames(chargeFrames);
  await page.keyboard.up('Space');
  await rec.frames(rollFrames);
}

const want = (k) => !ONLY || ONLY.includes(k);

try {
  const fields = [
    ['desk', 'The Desk', 'ArrowLeft'],
    ['lake', 'The Frozen Lake', 'ArrowRight'],
    ['golf', 'The Mini-Golf Course', 'ArrowLeft'],
    ['beach', 'The Beach', 'ArrowRight'],
    ['lawn', 'The Back Lawn', 'ArrowLeft'],
    ['street', 'The Cul-de-sac', 'ArrowRight'],
    ['gravel', 'The Gravel Pit', 'ArrowLeft'],
  ];
  for (const [tag, field, key] of fields) {
    if (!want(tag)) continue;
    const p = await open();
    await match(p, field);
    await p.screenshot({ path: `${OUT}/shots/${tag}-ring.png` });
    // A clip at 1280x720: smaller frames, same composition.
    await p.setViewport({ width: 1280, height: 720, deviceScaleFactor: 1 });
    await shotClip(p, `${tag}`, { aimKey: key });
    // The overhead view, after the shot settles.
    await p.setViewport({ width: 1280, height: 720, deviceScaleFactor: 1.5 });
    await p.evaluate(() => window.__vt.step(33));
    await p.screenshot({ path: `${OUT}/shots/${tag}-after.png` });
    await p.close();
    console.log('done', tag);
  }
  if (want('menu')) {
    const p = await open();
    await p.screenshot({ path: `${OUT}/shots/menu.png` });
    await press(p, 'Collection');
    await sleep(3000);
    await p.screenshot({ path: `${OUT}/shots/collection.png` });
    await p.close();
    console.log('done menu');
  }
} catch (e) {
  console.error(e);
} finally {
  await browser.close();
  server.httpServer.close();
}
