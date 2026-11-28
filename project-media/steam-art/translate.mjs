// Translate a Steam store source-en.txt into Valve's language files with the local model (Ollama).
//   node translate.mjs <i18n-dir> [lang ...]
// Writes <i18n-dir>/<lang>.txt; skips files that already exist. Keeps BBCode tags and product/feature names.
import fs from 'node:fs';
import path from 'node:path';

const dir = process.argv[2];
const LANGS = { schinese: 'Simplified Chinese', japanese: 'Japanese', koreana: 'Korean', german: 'German', spanish: 'Spanish (Spain)', brazilian: 'Brazilian Portuguese' };
const want = process.argv.slice(3).length ? process.argv.slice(3) : Object.keys(LANGS);
const src = fs.readFileSync(path.join(dir, 'source-en.txt'), 'utf8');
const MODEL = process.env.LLM_MODEL || 'qwen3.8:27b-mtp-q4_K_M';

for (const lang of want) {
  const out = path.join(dir, `${lang}.txt`);
  if (fs.existsSync(out)) { console.log('skip', out); continue; }
  const prompt = `Translate this Steam store page text from English into ${LANGS[lang]}.
Rules:
- Keep every BBCode tag ([h2], [/h2], [list], [*], [/list], [b], [i]) exactly, in the same places.
- Keep the section labels (lines like "SHORT DESCRIPTION:" and "ABOUT THIS GAME:") in English, exactly as written.
- Keep product names, app names, mode names, button names, voice/instrument/marble/field names and other in-app labels in English, so players find them in the app.
- Natural, fluent marketing tone a native store page would use. No added claims, no links, nothing left out.
- If a line is an editor's note in square brackets like "[OPTIONAL ...]" or "[OWNER ...]", keep it in English unchanged.
- Output only the translated text, nothing before or after it.

${src}`;
  const t0 = Date.now();
  const res = await fetch('http://127.0.0.1:11434/v1/chat/completions', {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ model: MODEL, messages: [{ role: 'user', content: prompt }], temperature: 0.2, max_tokens: 6000, reasoning_effort: 'none' }),
  });
  if (!res.ok) { console.error(lang, res.status, await res.text()); continue; }
  const j = await res.json();
  let text = (j.choices?.[0]?.message?.content || '').replace(/<think>[\s\S]*?<\/think>/g, '').trim();
  const tags = s => (s.match(/\[\/?(h2|list|\*|b|i)\]/g) || []).length;
  const note = tags(text) === tags(src) ? 'tags ok' : `TAG MISMATCH ${tags(text)} vs ${tags(src)}`;
  fs.writeFileSync(out, text + '\n', 'utf8');
  console.log(lang, `${((Date.now() - t0) / 1000).toFixed(0)}s`, text.length, 'chars', note);
}
