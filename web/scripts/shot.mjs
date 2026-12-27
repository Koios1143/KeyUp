// Take screenshots with the system's Edge/Chrome: node scripts/shot.mjs <URL> <output.png>
// [WIDTHxHEIGHT] [actions JSON]
// Actions:
// [["press","ArrowDown",3],["click","text=點歌"],["fill","input","abc"],["wait",500],["shot","other.png"],["eval","document.title"]]
import { chromium } from 'playwright-core';
const [url, out, size = '1600x900', acts = '[]'] = process.argv.slice(2);
const [width, height] = size.split('x').map(Number);
let b;
for (const channel of ['msedge', 'chrome']) {
  try {
    b = await chromium.launch({
      channel,
      args: [
        '--use-fake-device-for-media-stream',
        '--use-fake-ui-for-media-stream',
        '--autoplay-policy=no-user-gesture-required',
        '--mute-audio',
        '--disable-gpu',
      ],
    });
    break;
  } catch (e) {
    if (channel === 'chrome') throw e;
  }
}
const phone = width < 760,
  ctx = await b.newContext({
    viewport: { width, height },
    hasTouch: phone,
    isMobile: phone,
    deviceScaleFactor: phone ? 2 : 1,
    locale: 'zh-TW',
  }),
  p = await ctx.newPage();
p.on(
  'console',
  (m) => ['error', 'warning'].includes(m.type()) && console.log(`[${m.type()}]`, m.text()),
);
p.on('pageerror', (e) => console.log('[pageerror]', e.message));
await p.goto(url, { waitUntil: 'load' });
await p.waitForTimeout(1200);
for (const [k, a, x] of JSON.parse(acts)) {
  if (k === 'press') for (let i = 0; i < (x ?? 1); i++) await p.keyboard.press(a);
  else if (k === 'click') await p.click(a, { timeout: 5000 });
  else if (k === 'fill') await p.fill(a, x);
  else if (k === 'wait') await p.waitForTimeout(a);
  else if (k === 'shot') await p.screenshot({ path: a });
  else if (k === 'eval') console.log(JSON.stringify(await p.evaluate(a)));
}
await p.waitForTimeout(300);
await p.screenshot({ path: out });
await b.close();
