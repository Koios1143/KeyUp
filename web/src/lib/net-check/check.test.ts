import { afterEach, describe, expect, it, vi } from 'vitest';
import { checkConnection, mbps, median, whyDown } from './check';

describe('measuring', () => {
  it('median ignores one slow answer', () => {
    expect(median([20, 21, 900, 19, 22])).toBe(21);
    expect(median([10, 20])).toBe(15);
    expect(median([])).toBe(0);
  });
  it('speed leaves out the slow start', () => {
    // Slow for the first 300 ms, then 50 KB every 50 ms, which is 8 Mbps.
    const v = [
      ...Array.from({ length: 6 }, (_, i) => ({ at: i * 50, bytes: 5000 })),
      ...Array.from({ length: 12 }, (_, i) => ({ at: 300 + i * 50, bytes: 50_000 })),
    ];
    expect(mbps(v)).toBeCloseTo(8, 1);
    expect(mbps(v.slice(0, 1))).toBe(0);
    expect(
      mbps([
        { at: 0, bytes: 9 },
        { at: 1000, bytes: 125_000 },
      ]),
    ).toBeCloseTo(1, 5);
  });
  it('an old quick link is named as such', () => {
    expect(whyDown('a-b.trycloudflare.com', true)).toBe('expired');
    expect(whyDown('sing.example.com', true)).toBe('unreachable');
    expect(whyDown('a-b.trycloudflare.com', false)).toBe('no_internet');
  });
});

describe('checkConnection', () => {
  afterEach(() => vi.unstubAllGlobals());
  class Ws {
    onopen?: () => void;
    onerror?: () => void;
    static ok = true;
    constructor() {
      setTimeout(() => (Ws.ok ? this.onopen : this.onerror)?.());
    }
    close() {}
  }
  const json = (v: unknown, status = 200) =>
    new Response(JSON.stringify(v), { status, headers: { 'content-type': 'application/json' } });
  const world = (o: {
    down?: boolean;
    room?: number;
    secure?: boolean;
    ws?: boolean;
    speed?: number;
  }) => {
    Ws.ok = o.ws ?? true;
    vi.stubGlobal('WebSocket', Ws);
    vi.stubGlobal('isSecureContext', o.secure ?? true);
    vi.stubGlobal('RTCPeerConnection', undefined);
    vi.stubGlobal('navigator', { onLine: true, mediaDevices: {} });
    vi.stubGlobal('location', new URL('https://a-b.trycloudflare.com/r/583021'));
    vi.stubGlobal('fetch', async (u: string) => {
      if (o.down) throw new TypeError('failed');
      if (u.includes('/ping')) return json({ proof: 'x' });
      if (u.includes('/speed')) return new Response(null, { status: o.speed ?? 429 });
      return o.room === 200
        ? json({ name: 'G' })
        : json(
            {
              code: o.room === 429 ? 'rate_limited' : 'room_code_required',
              message: '',
              retryable: false,
            },
            o.room,
          );
    });
  };
  it('stops at the first step when the host is gone', async () => {
    world({ down: true });
    expect(await checkConnection({ code: '583021' })).toEqual([
      { step: 'reach', problem: 'expired', stops: true },
    ]);
  });
  it('all is well', async () => {
    world({ room: 200 });
    const seen: string[] = [],
      f = await checkConnection({ code: '583021', onfinding: (x) => seen.push(x.step) });
    expect(f.every((x) => !x.problem)).toBe(true);
    expect(seen).toEqual(['reach', 'latency', 'secure', 'socket', 'room']);
  });
  it('names every obstacle', async () => {
    world({ room: 403, secure: false, ws: false });
    const f = await checkConnection({ code: '1' });
    expect(f.filter((x) => x.problem).map((x) => [x.problem, !!x.stops])).toEqual([
      ['no_https', false],
      ['ws_blocked', true],
      ['room_gone', true],
    ]);
    world({ room: 429 });
    expect((await checkConnection({ code: '1' })).find((x) => x.step === 'room')?.problem).toBe(
      'wait',
    );
    world({});
    expect((await checkConnection()).some((x) => x.step === 'room')).toBe(false);
  });
  it('can be stopped', async () => {
    world({ room: 200 });
    const c = new AbortController();
    c.abort();
    await expect(checkConnection({ signal: c.signal })).rejects.toBeDefined();
  });
});
