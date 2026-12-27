import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Link, type PhoneMicState, type Wire } from './link';
import { FrameClock, HEADER, HostClock, db, pack } from './wire';

describe('wire', () => {
  it('packs what the host expects', () => {
    const b = pack(new Float32Array([0, -1, 2, 0.5]), 48_000, 2 ** 33 + 1, null),
      v = new DataView(b);
    expect([
      b.byteLength,
      v.getUint16(0, true),
      v.getUint16(2, true),
      v.getUint32(4, true),
      v.getFloat64(8, true),
    ]).toEqual([HEADER + 8, 1, 4, 48_000, 2 ** 33 + 1]);
    expect(v.getFloat64(16, true)).toBeNaN();
    expect([0, 1, 2, 3].map((i) => v.getInt16(HEADER + i * 2, true))).toEqual([
      0, -32767, 32767, 16384,
    ]);
    expect(db(new Float32Array(8).fill(0.1))).toBeCloseTo(-20, 1);
    expect(db(new Float32Array(8))).toBe(-120);
  });
  it('dates samples in spite of delays and a drifting clock', () => {
    // The audio clock runs 200 ppm fast, and arrival is at most 30 ms late.
    const c = new FrameClock(48_000);
    let worst = 0;
    for (let k = 0; k < 60_000 / 8; k++) {
      const end = (k + 1) * 384,
        real = end / 48.0096;
      c.push(end, 5000 + real + (k % 7 === 0 ? 0 : (k * 13) % 30));
      if (k > 100) worst = Math.max(worst, Math.abs(c.at(end) - (5000 + real)));
    }
    expect(worst).toBeLessThan(2.5);
  });
  it('trusts the fastest answer', () => {
    const h = new HostClock();
    expect(h.offset).toBeNull();
    h.push(0, 1040, 80);
    h.push(100, 1105, 110);
    h.push(200, 1290, 300);
    expect(h.offset).toBe(1000);
  });
});

class Fake implements Wire {
  onopen: Wire['onopen'] = null;
  onmessage: Wire['onmessage'] = null;
  onclose: Wire['onclose'] = null;
  readyState = 1;
  bufferedAmount = 0;
  sent: (string | ArrayBuffer)[] = [];
  send(d: string | ArrayBuffer) {
    this.sent.push(d);
  }
  close() {
    this.readyState = 3;
  }
  say(m: object) {
    this.onmessage?.({ data: JSON.stringify(m) });
  }
  drop(code?: string) {
    if (code) this.say({ type: 'error', code });
    this.readyState = 3;
    this.onclose?.();
  }
  get packets() {
    return this.sent.filter((s) => typeof s !== 'string') as ArrayBuffer[];
  }
}
describe('link', () => {
  beforeEach(() => {
    vi.useFakeTimers({ now: 1000 });
  });
  afterEach(() => {
    vi.useRealTimers();
  });
  const open = () => {
    const wires: Fake[] = [],
      states: PhoneMicState[] = [];
    const link = new Link({
      dial: () => {
        const f = new Fake();
        wires.push(f);
        return f;
      },
      now: () => Date.now(),
      onstate: (s) => states.push(s),
      captureMs: 10,
    });
    return { link, wires, states, last: () => link.state };
  };
  const ready = (w: Fake) => {
    w.onopen?.();
    w.say({ type: 'ready', mic_id: 'phone-1', server_ms: 0 });
  };

  it('sends dated audio once the host is ready, and drops it when the line is stuck', () => {
    const {
        link,
        wires: [w],
        last,
      } = open(),
      x = new Float32Array(384).fill(0.1);
    link.audio(x, 48_000, 0);
    expect(w.packets).toHaveLength(0);
    ready(w);
    expect(last()).toMatchObject({ phase: 'live', micId: 'phone-1' });
    expect(w.sent[0]).toBe('{"type":"hello","version":1}');
    link.audio(x, 48_000, 384);
    expect(new DataView(w.packets[0]).getFloat64(16, true)).toBeNaN();
    vi.advanceTimersByTime(8);
    w.say({ type: 'pong', t: Date.now() - 2, server_ms: 5000 });
    link.audio(x, 48_000, 768);
    const v = new DataView(w.packets[1]);
    // The earliest packet delivers sample 384 at 1000 ms, so sample 768 is at 1008 ms; subtract the
    // 10 ms capture latency and add the 3993 ms time offset.
    expect(v.getFloat64(8, true)).toBe(768);
    expect(v.getFloat64(16, true)).toBeCloseTo(1008 - 8 - 10 + 3993, 5);
    w.bufferedAmount = 20_000;
    link.audio(x, 48_000, 1152);
    expect(w.packets).toHaveLength(2);
    w.bufferedAmount = 0;
    link.audio(x, 48_000, 1536);
    expect(new DataView(w.packets[2]).getFloat64(8, true)).toBe(1536);
  });
  it('reconnects after interruptions but not after a refusal', () => {
    const { wires, last } = open();
    ready(wires[0]);
    wires[0].say({
      type: 'status',
      latency_ms: 31,
      jitter_ms: 4,
      loss_pct: 0,
      weak: true,
      speaker: true,
      muted: false,
    });
    expect(last()).toMatchObject({ latencyMs: 31, weak: true, speaker: true });
    wires[0].drop();
    expect(last()).toMatchObject({ phase: 'reconnecting', latencyMs: null });
    vi.advanceTimersByTime(250);
    expect(wires).toHaveLength(2);
    wires[1].drop('restart');
    vi.advanceTimersByTime(500);
    ready(wires[2]);
    expect(last().phase).toBe('live');
    wires[2].drop('replaced');
    expect(last()).toMatchObject({ phase: 'closed', error: 'replaced' });
    vi.advanceTimersByTime(60_000);
    expect(wires).toHaveLength(3);
  });
  it('waits for the main connection to come back before giving up', () => {
    const { wires, last } = open();
    ready(wires[0]);
    wires[0].drop('unauthorized');
    expect(last().phase).toBe('reconnecting');
    for (let i = 1; i < 30 && last().phase !== 'closed'; i++) {
      vi.advanceTimersByTime(3000);
      wires.at(-1)!.drop('unauthorized');
    }
    expect(last()).toMatchObject({ phase: 'closed', error: 'unauthorized' });
    expect(wires.length).toBeGreaterThan(3);
  });
  it('stops completely when closed', () => {
    const { link, wires, last } = open();
    ready(wires[0]);
    link.end(null);
    expect(last()).toMatchObject({ phase: 'closed', error: null });
    expect(wires[0].readyState).toBe(3);
    vi.advanceTimersByTime(60_000);
    expect(wires).toHaveLength(1);
  });
});
