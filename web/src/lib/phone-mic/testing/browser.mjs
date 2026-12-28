// A real browser with a fake microphone (one beep per second), sending to the kara-server test
// host_for_a_browser.
// node src/lib/phone-mic/testing/browser.mjs <vite URL> [chrome path]
import { chromium } from 'playwright-core';
const [base, executablePath] = process.argv.slice(2);
const b = await chromium.launch({
  ...(executablePath ? { executablePath } : { channel: 'chrome' }),
  headless: true,
  args: [
    '--use-fake-device-for-media-stream',
    '--use-fake-ui-for-media-stream',
    '--autoplay-policy=no-user-gesture-required',
    '--mute-audio',
  ],
});
try {
  const page = await (await b.newContext({ permissions: ['microphone'] })).newPage();
  page.on('console', (m) => console.log('[page]', m.text()));
  page.on('pageerror', (e) => console.log('[error]', e.message));
  await page.goto(`${base}/favicon.svg`);
  const states = await page.evaluate(async () => {
    const client = 'browser-test-client',
      url = `${location.origin.replace('http', 'ws')}/api/v1`,
      wait = (ms) => new Promise((r) => setTimeout(r, ms));
    const main = new WebSocket(`${url}/ws?client=${client}`);
    await new Promise((r, no) => {
      main.onopen = r;
      main.onerror = no;
    });
    main.send(
      JSON.stringify({ type: 'hello', kind: 'remote', room: null, token: null, name: 'Browser' }),
    );
    await wait(500);
    const { openPhoneMic } = await import('/src/lib/phone-mic/index.ts'),
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
          channelCount: 1,
        },
      });
    const seen = [],
      t0 = performance.now();
    let last;
    const link = openPhoneMic({
      stream,
      client,
      onstate: (s) => {
        const { levelDb, ...r } = s,
          k = JSON.stringify(r);
        if (k !== last) {
          last = k;
          seen.push([Math.round(performance.now() - t0), k]);
        }
      },
    });
    // The main thread is blocked on purpose; the audio must not be interrupted.
    await wait(6000);
    for (let i = 0; i < 6; i++) {
      const end = performance.now() + 400;
      while (performance.now() < end);
      await wait(100);
    }
    await wait(5000);
    link.close();
    await wait(300);
    seen.push(['settings', JSON.stringify(stream.getAudioTracks()[0].getSettings())]);
    return seen;
  });
  for (const s of states) console.log(...s);
} finally {
  await b.close();
}
