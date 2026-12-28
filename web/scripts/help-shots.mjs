// Images for the help page: captured from KeyUp's own interface on demo screens, one set for each
// of the four languages.
// Run npm run mock first, then node scripts/help-shots.mjs [URL]. Regenerate after the screens
// change.
import { mkdirSync, writeFileSync } from 'node:fs';
import { chromium } from 'playwright-core';
const base = process.argv[2] ?? 'http://127.0.0.1:5390',
  out = new URL('../public/help/', import.meta.url),
  W = 720,
  H = 450;
const b = await chromium.launch({
  channel: 'chrome',
  args: ['--mute-audio', '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'],
});
/**
 * Each image is anchored at the top left of `at`, padded slightly and cropped to a fixed ratio.
 * `zoom` keeps text readable in small images.
 */
const shots = [
  { id: 'create', url: '/room', at: 'main .two > div', hide: 'main > p', pad: [32, 24], zoom: 1.2 },
  { id: 'friends', url: '/room?online=together', at: 'main .top > div', pad: [28, 18], zoom: 1.15 },
  {
    id: 'share',
    url: '/room?online=together&link',
    at: 'main .top > div',
    pad: [28, 18],
    zoom: 1.15,
  },
  {
    id: 'own',
    url: '/settings/network?own',
    click: '.own button',
    at: '#s-public_url',
    pad: [28, 14],
    zoom: 1.15,
    width: 820,
  },
  {
    id: 'lan',
    url: '/settings/network',
    at: '#s-lan',
    hide: 'h3, #s-room_code',
    pad: [20, 10],
    zoom: 1.1,
    width: 654,
  },
  { id: 'join', url: '/r/583021?new', at: 'form', pad: [24, 56], zoom: 1.5, width: 480 },
];
const only = process.argv[3] ? process.argv[3].split(',') : null;
for (const lang of ['zh-Hant', 'zh-Hans', 'en', 'ja']) {
  mkdirSync(new URL(`${lang}/`, out), { recursive: true });
  for (const s of shots) {
    if (only && !only.includes(s.id)) continue;
    const ctx = await b.newContext({
        viewport: { width: s.width ?? 1280, height: 1600 },
        deviceScaleFactor: s.zoom,
        locale: lang,
      }),
      p = await ctx.newPage();
    await p.addInitScript((l) => localStorage.setItem('kara-lang', l), lang);
    await p.goto(base + s.url, { waitUntil: 'load' });
    await p.evaluate(() => document.fonts.ready);
    await p.waitForTimeout(1200);
    if (s.click) {
      await p.click(s.click);
      await p.waitForTimeout(500);
    }
    if (s.hide) await p.addStyleTag({ content: `${s.hide} { visibility: hidden; }` });
    const box = await p.locator(s.at).first().boundingBox(),
      k = s.zoom,
      w = W / k,
      h = H / k;
    const clip = {
      x: Math.max(0, box.x - s.pad[0]),
      y: Math.max(0, box.y - s.pad[1]),
      width: w,
      height: h,
    };
    const png = await p.screenshot({ clip });
    // Chrome only saves PNG, so use the page to convert to WebP.
    const webp = await p.evaluate(
      async ([d, w, h]) => {
        const i = await createImageBitmap(await (await fetch(`data:image/png;base64,${d}`)).blob()),
          c = new OffscreenCanvas(w, h);
        c.getContext('2d').drawImage(i, 0, 0, w, h);
        const r = new Uint8Array(
          await (await c.convertToBlob({ type: 'image/webp', quality: 0.86 })).arrayBuffer(),
        );
        let s = '';
        for (const x of r) s += String.fromCharCode(x);
        return btoa(s);
      },
      [png.toString('base64'), W, H],
    );
    writeFileSync(new URL(`${lang}/${s.id}.webp`, out), Buffer.from(webp, 'base64'));
    if (process.argv[4]) writeFileSync(`${process.argv[4]}/${lang}-${s.id}.png`, png);
    await ctx.close();
  }
}
await b.close();
