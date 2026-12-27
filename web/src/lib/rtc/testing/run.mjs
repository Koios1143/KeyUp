// WebRTC tests in a real browser, run in web/: node src/lib/rtc/testing/run.mjs
// [chain,turns,split,phone,private,recover,six]
// It starts its own vite without file watching (port RTC_TEST_PORT, default 5364) and closes it at
// the end.
// Each singer emits a short tone on the beat they hear; the others measure when it arrives, and the
// error is how many milliseconds off it sounds.
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
const only = process.argv[2],
  server = await createServer({
    mode: 'mock',
    cacheDir: 'node_modules/.vite-rtc-test',
    logLevel: 'error',
    server: { port: Number(process.env.RTC_TEST_PORT ?? 5364), hmr: false, watch: null },
  });
await server.listen();
const base = server.resolvedUrls.local[0].replace(/\/$/, '');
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
        '--disable-background-timer-throttling',
        '--disable-renderer-backgrounding',
        '--disable-backgrounding-occluded-windows',
      ],
    });
    break;
  } catch (e) {
    if (channel === 'chrome') throw e;
  }
}
let failed = 0;
const check = (name, ok, info = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name} ${info}`);
  if (!ok) failed++;
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms)),
  median = (a) => [...a].sort((x, y) => x - y)[a.length >> 1],
  n1 = (x) => (x == null ? 'n/a' : x.toFixed(1));
async function open(ids, q) {
  const ctx = await b.newContext({ permissions: ['microphone'] }),
    at = Date.now() + 500,
    pages = {};
  for (const me of ids) {
    const p = (pages[me] = await ctx.newPage());
    p.on('pageerror', (e) => check(`${me} pageerror`, false, e.message));
    await p.goto(
      `${base}/src/lib/rtc/testing/loopback.html?${new URLSearchParams({ me, ids: ids.join(), at: String(at), ...q })}`,
      { timeout: 90_000 },
    );
    await p.click('#go');
  }
  return { ctx, pages };
}
const read = (p) => p.evaluate(() => window.api.read());
async function connected(pages, n, ms = 20_000) {
  const t0 = Date.now();
  for (;;) {
    const s = await Promise.all(
      Object.values(pages).map((p) =>
        p.evaluate(() => window.rtc.peers.filter((x) => x.state === 'connected').length),
      ),
    );
    if (s.every((x, i) => x === (Array.isArray(n) ? n[i] : n))) return Date.now() - t0;
    if (Date.now() - t0 > ms) return null;
    await wait(100);
  }
}
async function align(name, p, from, limit) {
  const r = await read(p),
    h = r.hits.filter((x) => x.from === from).map((x) => x.error);
  const m = median(h);
  check(
    `${name}: hears ${from} on the beat`,
    h.length >= 4 && Math.abs(m) < limit,
    `median ${n1(m)} ms, spread ${n1(Math.max(...h) - Math.min(...h))} ms, n=${h.length}, delay ${r.delay}`,
  );
  return r;
}
const tests = {
  async chain() {
    const { ctx, pages } = await open(['a', 'b', 'c'], { mode: 'chain', sing: 'a,b,c' }),
      t = await connected(pages, 2);
    check('mesh of 3 connects', t !== null, `${t} ms`);
    await wait(9000);
    for (const p of Object.values(pages)) await read(p);
    await wait(7000);
    await align('b', pages.b, 'a', 30);
    const c = await align('c', pages.c, 'a', 30);
    await pages.c.evaluate(() => 0);
    const a = await read(pages.a);
    check('a hears nobody', a.hits.length === 0 && a.delay === 0, `${a.hits.length} hits`);
    check('c is later than b', c.delay > (await read(pages.b)).delay);
    const lat = c.sent.filter((m) => m.type === 'set_member' && m.latency_ms !== null);
    check(
      'latency reported, rate limited',
      lat.length > 0 && lat.length <= 5,
      JSON.stringify(lat.map((m) => m.latency_ms)),
    );
    console.log(
      '     peers at c',
      c.peers
        .map((x) => `${x.id} rtt ${n1(x.rttMs)} latency ${n1(x.latencyMs)} ${x.quality}`)
        .join('; '),
    );
    console.log('     codec', JSON.stringify(await pages.a.evaluate(() => window.api.codec())));
    await wait(5000);
    const c2 = await read(pages.c),
      hb = c2.hits.filter((x) => x.from === 'b').map((x) => x.error);
    check(
      'c: hears b on the beat',
      hb.length >= 3 && Math.abs(median(hb)) < 30,
      `median ${n1(median(hb))} ms, n=${hb.length}`,
    );
    await pages.a.evaluate(() => window.api.sendPitch());
    await wait(400);
    const pb = (await read(pages.b)).pitch;
    check(
      'pitch arrives with the sender id',
      pb.length === 1 && pb[0].from === 'a' && pb[0].frames[0].midi === 60.5,
    );
    await ctx.close();
  },
  async turns() {
    const { ctx, pages } = await open(['a', 'b'], { mode: 'turns', sing: 'a' });
    check('two pages connect', (await connected(pages, 1)) !== null);
    await wait(8000);
    await read(pages.b);
    await wait(6000);
    await align('listener', pages.b, 'a', 30);
    await ctx.close();
  },
  async split() {
    const { ctx, pages } = await open(['a', 'b'], { mode: 'split', sing: 'a,b' });
    check('two pages connect', (await connected(pages, 1)) !== null);
    await wait(6000);
    const r = await read(pages.b),
      h = r.hits.filter((x) => x.from === 'a').map((x) => x.error),
      late = r.peers[0].late;
    check('singers stay on time', r.delay === 0);
    check(
      'shown lateness matches what is heard',
      h.length > 2 && Math.abs(median(h) - late) < 35,
      `heard ${n1(median(h))} ms late, shown ${n1(late)} ms`,
    );
    await ctx.close();
  },
  async phone() {
    const { ctx, pages } = await open(['stage', 'ph1'], { mode: 'local', sing: 'ph1' });
    const t = await connected(pages, 1);
    check('phone mic connects to the stage', t !== null, `${t} ms`);
    await wait(5000);
    await read(pages.stage);
    await wait(6000);
    const s = await read(pages.stage),
      h = s.hits.filter((x) => x.from === 'ph1').map((x) => x.error),
      real = median(h),
      ph = await read(pages.ph1);
    check(
      'estimated latency is close to the real one',
      h.length > 3 && Math.abs(s.phoneLatency - 10 - real) < 30,
      `real ${n1(real)} ms, estimated ${n1(s.phoneLatency)} ms (includes 10 ms device capture)`,
    );
    check(
      'phone shows the same number',
      Math.abs(ph.heardMs - s.phoneLatency) < 15,
      `${ph.heardMs}`,
    );
    await ctx.close();
  },
  async private() {
    for (const stage of ['stage', 'a-stage']) {
      const ids = [stage, 'ph1', 'singer'],
        { ctx, pages } = await open(ids, { mode: 'local', sing: `${stage},ph1` }),
        t = await connected(pages, [1, 1, 0]);
      check(`${stage}: only the stage and the phone connect`, t !== null, `${t} ms`);
      await wait(3000);
      const s = await pages[stage].evaluate(() => window.api.inbound()),
        p = await pages.ph1.evaluate(() => window.api.inbound());
      check('the stage receives the phone', s.packets > 20, JSON.stringify(s));
      check(
        'the phone receives nothing from the stage microphone',
        p.packets === 0 && s.sending === 0,
        JSON.stringify(p),
      );
      const all = (f, a) => Promise.all(Object.values(pages).map((x) => x.evaluate(f, a)));
      await pages[stage].close();
      delete pages[stage];
      await all((id) => window.api.leave(id), stage);
      await pages.singer.evaluate(() => window.api.knock('ph1'));
      await wait(1500);
      check(
        'a guest who joined as singer gets no connection',
        (await pages.ph1.evaluate(() => !window.rtc.peers.some((x) => x.id === 'singer'))) &&
          (await pages.ph1.evaluate(() => window.rtc.target === null)),
      );
      let off = false;
      for (let i = 0; i < 200 && !off; i++) {
        await wait(100);
        off = await pages.ph1.evaluate(() => !window.api.micOn() && !window.rtc.use.phoneMic);
      }
      check(
        'the microphone closes when no stage is left',
        off && (await pages.ph1.evaluate(() => window.api.gone())) === 1,
      );
      check(
        'it does not open without a stage',
        await pages.ph1.evaluate(
          async () =>
            (await window.api.start()) === false && !window.api.micOn() && window.rtc.mic === 'off',
        ),
      );
      await ctx.close();
    }
  },
  async recover() {
    const { ctx, pages } = await open(['a', 'b'], { mode: 'turns', sing: 'a', real: '1' });
    check('two pages connect', (await connected(pages, 1)) !== null);
    const m = await pages.a.evaluate(async () => {
      const ok = await window.rtc.micOn();
      await new Promise((r) => setTimeout(r, 2500));
      return { ok, level: window.rtc.level, err: window.rtc.micError };
    });
    check('fake microphone opens', m.ok, JSON.stringify(m));
    await wait(1500);
    const lv = await pages.b.evaluate(async () => {
      let x = 0;
      for (let i = 0; i < 40; i++) {
        x = Math.max(x, window.rtc.peers[0]?.level ?? 0);
        await new Promise((r) => setTimeout(r, 50));
      }
      return x;
    });
    check('listener sees the speaking level', lv > 0.1, n1(lv * 100));
    await pages.a.evaluate(() => window.rtc.setMuted(true));
    await wait(1200);
    check('mute is visible to others', await pages.b.evaluate(() => window.rtc.peers[0].muted));
    await pages.b.reload();
    await pages.b.click('#go');
    const t = await connected(pages, 1);
    check('recovers after the other page reloads', t !== null, `${t} ms`);
    await pages.a.evaluate(() => window.api.leave('b'));
    await pages.b.evaluate(() => window.api.leave('a'));
    await wait(600);
    await pages.a.evaluate(() => window.api.back('b'));
    await pages.b.evaluate(() => window.api.back('a'));
    check('still connected after a short server drop', (await connected(pages, 1)) !== null);
    await pages.a.evaluate(() => window.api.expel('b'));
    await wait(300);
    check(
      'a removed member is cut off at once',
      await pages.a.evaluate(() => window.rtc.peers.length === 0),
    );
    await ctx.close();
  },
  async six() {
    const ids = ['a', 'b', 'c', 'd', 'e', 'f'],
      { ctx, pages } = await open(ids, { mode: 'turns', sing: 'a' }),
      t = await connected(pages, 5, 30_000);
    check('six people connect to each other', t !== null, `${t} ms`);
    await ctx.close();
  },
};
for (const [k, f] of Object.entries(tests))
  if (!only || only.split(',').includes(k)) {
    console.log(`# ${k}`);
    try {
      await f();
    } catch (e) {
      check(k, false, e.message);
    }
  }
await b.close();
await server.close();
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
