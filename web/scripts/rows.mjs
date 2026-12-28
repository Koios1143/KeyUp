// Check the four song row styles in the song selection list: capture each style and confirm that
// the title, difficulty, rank and the bottom-right buttons do not cover each other.
// node scripts/rows.mjs <URL> <output folder> [sign-in token] [which song, the first by default]
import { mkdirSync } from 'node:fs';
import { chromium } from 'playwright-core';
const [url, out, token = '', pick = ''] = process.argv.slice(2),
  LOOKS = ['tinted', 'block', 'number', 'cover'],
  SIZES = [
    [1600, 900],
    [1920, 1080],
    [1280, 720],
    [900, 700],
    [1024, 480],
  ];
mkdirSync(out, { recursive: true });
const b = await chromium
  .launch({ channel: 'msedge', args: ['--mute-audio'] })
  .catch(() => chromium.launch({ channel: 'chrome', args: ['--mute-audio'] }));
let bad = 0;
const say = (name, list) => {
  if (list.length) {
    bad += list.length;
    console.log(name, list.join('; '));
  }
};
/** Any two visible parts of a row that intersect count as an overlap. */
const overlaps = () => {
  const box = (e) => {
    if (!e) return null;
    const r = document.createRange();
    r.selectNodeContents(e);
    const a = r.getBoundingClientRect(),
      c = e.getBoundingClientRect();
    return a.width && c.width
      ? {
          l: Math.max(a.left, c.left),
          r: Math.min(a.right, c.right),
          t: Math.max(a.top, c.top),
          b: Math.min(a.bottom, c.bottom),
        }
      : null;
  };
  const hit = (a, c) =>
      a &&
      c &&
      Math.min(a.r, c.r) - Math.max(a.l, c.l) > 1.5 &&
      Math.min(a.b, c.b) - Math.max(a.t, c.t) > 1.5,
    disc = document.querySelector('.main button')?.getBoundingClientRect(),
    out = [];
  const k = disc && {
      l: disc.left + 14,
      r: disc.right - 14,
      t: disc.top + 14,
      b: disc.bottom - 14,
    },
    foot = innerWidth <= 1400 && disc ? disc.top - 8 : innerHeight - 72;
  for (const li of document.querySelectorAll('li[data-song]')) {
    const name = li.querySelector('.txt b').textContent.slice(0, 12),
      parts = {
        title: box(li.querySelector('.txt b')),
        artist: box(li.querySelector('.txt small')),
        level: box(li.querySelector('.lv > b') ?? li.querySelector('.lv')),
        ticks: box(li.querySelector('.ticks')),
        rank:
          li.querySelector('.em') &&
          (({ left: l, right: r, top: t, bottom: b }) => ({ l, r, t, b }))(
            li.querySelector('.em').getBoundingClientRect(),
          ),
      };
    const keys = Object.keys(parts);
    if (li.getBoundingClientRect().bottom < 200) continue;
    keys.forEach((x, i) => {
      keys.slice(i + 1).forEach((y) => {
        if (hit(parts[x], parts[y])) out.push(`${name}: ${x}/${y}`);
      });
      const p = parts[x];
      if (p && x !== 'title' && x !== 'artist' && p.t < foot - 30 && hit(p, k))
        out.push(`${name}: ${x} is under the button`);
      if (p && p.r > innerWidth) out.push(`${name}: ${x} leaves the screen`);
    });
  }
  const o = document.querySelector('.w > .open'),
    li = document.querySelector('li.open.on');
  if (o && li) {
    const q = box(o),
      r = li.getBoundingClientRect(),
      t = box(li.querySelector('.txt small'));
    if (q.b > r.bottom + 1) out.push('details are taller than the row');
    if (q.r > innerWidth) out.push('details leave the screen');
    if (hit(q, t)) out.push('details cover the artist');
    if (hit(q, box(li.querySelector('.ticks')))) out.push('details cover the difficulty');
  }
  return out;
};
await Promise.all(
  LOOKS.map(async (look) => {
    for (const [width, height] of SIZES) {
      const c = await b.newContext({ viewport: { width, height }, locale: 'zh-TW' }),
        p = await c.newPage(),
        name = `${look}-${width}`;
      p.on('pageerror', (e) => say(name, [e.message]));
      await c.addInitScript(
        ([t]) => {
          if (t) localStorage.setItem('kara_token', t);
        },
        [token],
      );
      await p.route('**/api/v1/me', async (r) => {
        if (r.request().method() !== 'GET') return r.fulfill({ status: 204 });
        const a = await r.fetch(),
          j = await a.json();
        j.ui.theme.song_row = look;
        await r.fulfill({ response: a, json: j });
      });
      await p.goto(url);
      await p.locator('li[data-song]').first().waitFor();
      if (pick) {
        await p.keyboard.type(pick);
        await p.waitForTimeout(900);
        await p.keyboard.press('Escape');
      }
      await p.waitForTimeout(1300);
      if (!(await p.locator(`li.${look}`).count())) say(name, ['the style is not used']);
      say(name, await p.evaluate(overlaps));
      await p.screenshot({ path: `${out}/${name}.png` });
      for (let i = 0; i < 3; i++) {
        await p.keyboard.press('ArrowDown');
        await p.waitForTimeout(700);
        say(`${name} +${i + 1}`, await p.evaluate(overlaps));
      }
      await c.close();
    }
  }),
);
await b.close();
console.log(bad ? `${bad} problems` : 'ok');
process.exit(bad ? 1 : 0);
