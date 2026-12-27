import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Chart, ClientMessage, Room } from '@/lib/api/types';
import { fakeBrowser } from '@/lib/state/testing/ws';
import { FakeEngine } from './engine/testing/engine';

vi.mock('./engine/browser', async () => ({
  BrowserEngine: (await import('./engine/testing/engine')).FakeEngine,
}));
vi.mock('./engine/native', async () => ({
  NativeEngine: (await import('./engine/testing/engine')).FakeEngine,
}));
vi.mock('@/lib/rtc', async () => (await import('./engine/testing/engine')).fakeRtc());
const net = vi.hoisted(() => ({
  settings: null as Promise<unknown> | null,
  chart: null as unknown,
  put: vi.fn(),
  saved: vi.fn(),
}));
vi.mock('@/lib/api', async (real) => ({
  ...(await real<object>()),
  api: {
    settings: () => net.settings ?? Promise.reject(new Error('owner only')),
    chart: async () => net.chart,
    f0: async () => null,
    putRecording: net.put,
    performance: net.saved,
  },
}));

const line = (id: string, a: number) => ({
  id,
  part: 'all',
  start_ms: a,
  end_ms: a + 1000,
  background: false,
  tokens: [{ text: id, start_ms: a, end_ms: a + 1000 }],
});
const chart = () =>
  ({
    version: 1,
    offset_ms: 0,
    lines: [line('l1', 1000), line('l2', 3000)],
    notes: [{ start_ms: 1000, end_ms: 2000, midi: 60, part: 'all', line: 0 }],
    beats_ms: [],
  }) as unknown as Chart;
const who = (id: string, part: string, mic: string | null = null) => ({
  part,
  profile: { id, name: id },
  mic_id: mic,
  member_id: null,
});
const mkRoom = (x: Partial<Room> = {}): Room =>
  ({
    id: 'r',
    code: '1',
    is_local: true,
    mode: 'local',
    phase: 'singing',
    host: 'm1',
    shared_mic: false,
    mics: [],
    members: [{ id: 'm1', kind: 'stage', connected: true }],
    queue: [],
    history: [],
    current: {
      id: 'q1',
      song: {
        id: 's1',
        title: 'S',
        parts: 1,
        mode: 'full',
        duration_ms: 60000,
        readiness: { playable: true },
      },
      singers: [who('a', 'a')],
      key: 0,
      rate: 1,
      scoring: true,
    },
    transport: {
      playing: true,
      position_ms: 0,
      at: 0,
      rate: 1,
      key: 0,
      mix: { instrumental: 1, lead: 0, backing: 0, mic: 1 },
      loop_ms: null,
      fill_in: false,
    },
    ...x,
  }) as unknown as Room;
type Inside = {
  setup(r: string): void;
  open(i: unknown): Promise<void>;
  follow(t: unknown, singing: boolean): void;
  cut(): void;
  recast(): void;
  shift(v: number): void;
  micSlots: unknown[];
  problem: string | null;
  micOpts: { monitor: string; roundTripMs: number | null };
  retry(): void;
  dispose(): void;
};

describe('Stage', () => {
  let room: (typeof import('@/lib/state/room.svelte'))['room'], s: Inside, sent: ClientMessage[];
  const flush = async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
  };
  const start = async (r = mkRoom()) => {
    const { Stage } = await import('./stage.svelte');
    ({ room } = await import('@/lib/state/room.svelte'));
    sent = [];
    (await import('@/lib/state/socket')).socket.hello.kind = 'stage';
    room.room = r;
    room.memberId = 'm1';
    room.online = true;
    room.send = (m) => void sent.push(m);
    s = new Stage() as unknown as Inside;
    s.setup('host');
    await s.open(room.current);
    return FakeEngine.last;
  };
  const positions = () => sent.filter((m) => m.type === 'position');
  beforeEach(() => {
    fakeBrowser('/stage');
    vi.stubGlobal('navigator', { permissions: { query: async () => ({ state: 'granted' }) } });
    net.settings = null;
    net.chart = chart();
    FakeEngine.all = [];
  });
  afterEach(() => {
    s?.dispose();
    vi.unstubAllGlobals();
  });

  it('gives late settings to the engine without asking for a microphone it has not opened', async () => {
    let late!: (x: unknown) => void;
    net.settings = new Promise((r) => {
      late = r;
    });
    const e = await start();
    await flush();
    expect(e.mics.at(-1)).toMatchObject({ monitor: 'off' });
    late({ audio: { monitor: 'software', round_trip_ms: 123, master: 1 } });
    await flush();
    expect(s.micOpts).toMatchObject({ monitor: 'software', roundTripMs: 123 });
    expect(e.mics.at(-1)).toMatchObject({ monitor: 'software', roundTripMs: 123 });
    expect(e.micOptions.mics).toHaveLength(1);
  });
  it('does not trigger a permission prompt', async () => {
    vi.stubGlobal('navigator', { permissions: { query: async () => ({ state: 'prompt' }) } });
    net.settings = Promise.resolve({ audio: { monitor: 'software', round_trip_ms: 80 } });
    const e = await start();
    await flush();
    expect(e.mics.length).toBeGreaterThan(0);
    for (const m of e.mics) expect(m.mics).toEqual([]);
    expect(e.mics.at(-1)).toMatchObject({ roundTripMs: 80 });
  });
  it('offers recovery when the song stops loading midway, and continues from there', async () => {
    const e = await start();
    e.pos = 30_000;
    e.set({ status: 'failed' });
    expect(s.problem).toBe('audio');
    expect(positions().at(-1)).toMatchObject({ position_ms: 30_000, playing: false });
    s.retry();
    await flush();
    expect(s.problem).toBeNull();
    expect(FakeEngine.last).toBe(e);
    expect(e.loads.at(-1)!.opts.startMs).toBe(30_000);
  });
  it('builds a new engine when the audio processor stopped', async () => {
    const e = await start();
    e.pos = 5000;
    e.broken = true;
    e.set({ status: 'failed' });
    s.retry();
    await flush();
    expect(e.disposed).toBe(true);
    expect(FakeEngine.last).not.toBe(e);
    expect(FakeEngine.last.loads.at(-1)!.opts.startMs).toBe(5000);
    expect(s.problem).toBeNull();
  });
  it('keeps the scores when a microphone changes, also after the lyrics were moved', async () => {
    const e = await start();
    s.micSlots = [{ index: 0, id: null, profileId: null }];
    e.set({ mics: [{ index: 0, label: '', status: 'on' }] });
    s.recast();
    expect(e.cast.at(-1)!.opts).toMatchObject({ keep: true });
    expect(e.cast.at(-1)!.singers[0]).toMatchObject({ source: 'local', mic: 0 });
    const first = e.cast.at(-1)!.chart;
    s.shift(200);
    expect(e.offsets).toEqual([200]);
    e.set({ mics: [] });
    s.recast();
    expect(e.cast.at(-1)!.opts).toMatchObject({ keep: true });
    expect(e.cast.at(-1)!.chart).toBe(first);
  });
  it('shares the browser microphone only for the song it was chosen for', async () => {
    const two = { ...mkRoom().current!, singers: [who('a', 'a'), who('b', 'b')] as never },
      e = await start(mkRoom({ current: two }));
    const st = s as unknown as { shared: boolean; sharedFor: string | null };
    expect(e.loads[0].opts).toMatchObject({ shared: false });
    st.sharedFor = 'q1';
    expect(st.shared).toBe(true);
    room.room!.current = { ...two, id: 'q2' };
    expect(st.shared).toBe(false);
  });
  it('shows only the latest key change, for two seconds', async () => {
    vi.useFakeTimers();
    try {
      await start();
      const st = s as unknown as {
        notices: { kind: string; text: string }[];
        notice(k: string, t: string): void;
      };
      st.notice('queue', 'hi');
      st.notice('tune', 'Key +1');
      st.notice('tune', 'Key +2');
      expect(st.notices.map((x) => x.text)).toEqual(['hi', 'Key +2']);
      vi.advanceTimersByTime(2100);
      expect(st.notices.map((x) => x.text)).toEqual(['hi']);
    } finally {
      vi.useRealTimers();
    }
  });
  it('one microphone chosen for two singers counts as shared', async () => {
    const e = await start(
      mkRoom({
        current: {
          ...mkRoom().current!,
          singers: [who('a', 'a', 'x'), who('b', 'b', 'x')] as never,
        },
      }),
    );
    expect(e.loads[0].opts).toMatchObject({ shared: true });
    expect(e.loads[0].opts.singers).toHaveLength(1);
  });

  it('divides the song in a relay, also on one microphone', async () => {
    const line = (k: number) => ({
      id: `l${k}`,
      start_ms: k * 2000,
      end_ms: k * 2000 + 1500,
      part: 'a',
      background: false,
      tokens: [{ text: 'x', start_ms: k * 2000, end_ms: k * 2000 + 1500 }],
    });
    net.chart = {
      version: 1,
      song_id: 's',
      offset_ms: 0,
      beats_ms: [],
      downbeats_ms: [],
      lines: [0, 1, 2].map(line),
      notes: [0, 1, 2].map((k) => ({
        start_ms: k * 2000,
        end_ms: k * 2000 + 1000,
        midi: 60,
        part: 'a',
        line: k,
      })),
    };
    try {
      const two = {
          ...mkRoom().current!,
          relay: { order: 'line', plan: 'aba' },
          singers: [who('a', 'a', 'x'), who('b', 'b', 'x')] as never,
        },
        e = await start(mkRoom({ current: two as never })),
        st = s as unknown as {
          relay: boolean;
          joined: boolean;
          prep: { chart: { lines: { part: string }[] } };
        };
      expect(st.relay).toBe(true);
      expect(st.joined).toBe(false);
      expect(e.loads[0].opts.singers.map((x) => x.scorePart)).toEqual(['a', 'b']);
      expect(st.prep.chart.lines.map((l) => l.part)).toEqual(['a', 'b', 'a']);
      room.room!.current!.relay = { order: 'custom', plan: 'bba' };
      s.recast();
      expect(st.prep.chart.lines.map((l) => l.part)).toEqual(['b', 'b', 'a']);
      room.room!.current!.relay = { order: 'custom', plan: 'b' };
      s.recast();
      expect(st.relay).toBe(false);
    } finally {
      net.chart = null;
    }
  });

  describe('recording', () => {
    const wav = new Blob(['x']),
      take = (people: string[], heard = 9) => ({
        people,
        heard,
        wav,
        mic: 0,
        rate: 1,
        keys: [{ at_ms: 0, key: 0 }],
      }),
      score = { coverage: 1, total: 90 },
      on = (features: object) => (session.info = { features } as never);
    let out: string[] = [],
      session: (typeof import('@/lib/state/session.svelte'))['session'];
    beforeEach(async () => {
      ({ session } = await import('@/lib/state/session.svelte'));
      on({ recording: true, scoring: true });
      net.put.mockReset().mockResolvedValue({});
      net.saved.mockReset().mockResolvedValue({});
      out = ['b'];
    });
    afterEach(() => {
      session.info = null;
    });
    const duet = (x: object = {}, a = 'x', b = 'y') =>
      mkRoom({
        mics: [{ id: 'x' }, { id: 'y' }] as never,
        current: {
          ...mkRoom().current!,
          singers: [who('a', 'a', a), who('b', 'b', b)] as never,
          record: true,
          unrecorded: out,
          ...x,
        },
      });
    const sing = async (r: Room) => {
      const e = await start(r);
      s.micSlots = [
        { index: 0, id: 'x', profileId: null },
        { index: 1, id: 'y', profileId: null },
      ];
      e.set({ mics: [0, 1].map((index) => ({ index, label: '', status: 'on' as const })) });
      s.recast();
      await flush();
      return e;
    };
    const finish = async (e: FakeEngine) => {
      e.scores = e.cast.at(-1)!.singers.map((singer) => ({ singer, score }));
      e.emit('ended', {});
      await flush();
      return (
        sent.find((m) => m.type === 'finished') as {
          result: { id: string; profile_id: string; score: unknown }[];
        }
      ).result;
    };
    it('records only the microphones of people who agreed', async () => {
      const e = await sing(duet());
      expect(e.recorded.at(-1)).toEqual({ mics: [{ mic: 0, key: 'a' }], people: ['a'] });
    });
    it('records nothing while the switch of the host is off', async () => {
      on({ recording: false, scoring: true });
      const e = await sing(duet());
      expect(e.recorded.every((r) => !r.mics.length)).toBe(true);
    });
    it('needs everybody on a shared microphone', async () => {
      let e = await sing(duet({}, 'x', 'x'));
      expect(e.recorded.at(-1)!.mics).toEqual([]);
      s.dispose();
      out = [];
      e = await sing(duet({}, 'x', 'x'));
      expect(e.recorded.at(-1)!.mics).toEqual([{ mic: 0, key: 'a,b' }]);
    });
    it('stops as soon as somebody opts out', async () => {
      out = [];
      const e = await sing(duet());
      expect(e.recorded.at(-1)!.mics).toHaveLength(2);
      room.room!.current!.unrecorded = ['b'];
      (s as unknown as { consent(): void }).consent();
      expect(e.recorded.at(-1)).toEqual({ mics: [{ mic: 0, key: 'a' }], people: ['a'] });
    });
    it('goes on recording when the next song is loaded with the microphones already on', async () => {
      out = [];
      const e = await sing(duet());
      room.room!.current = {
        ...room.current!,
        id: 'q2',
        song: { ...room.current!.song, id: 's2' },
      };
      const st = s as unknown as { item: { id: string }; consent(): void },
        up = s.open(room.current);
      for (let i = 0; i < 20 && st.item.id !== 'q2'; i++) await Promise.resolve();
      st.consent();
      /* The room state arrives before the chart has finished downloading. */
      await up;
      await flush();
      expect(e.loads.at(-1)!.src.song.id).toBe('s2');
      expect(e.recorded.at(-1)).toEqual({
        mics: [
          { mic: 0, key: 'a' },
          { mic: 1, key: 'b' },
        ],
        people: ['a', 'b'],
      });
    });
    it('uploads one file per microphone', async () => {
      out = [];
      const e = await sing(duet());
      e.takes = [take(['a'], 2), take(['a'], 9), take(['b'])];
      const r = await finish(e);
      const meta = { rate: 1, keys: [{ at_ms: 0, key: 0 }], fx: expect.anything() };
      expect(net.put.mock.calls).toEqual([
        [r[0].id, wav, [], meta],
        [r[1].id, wav, [], meta],
      ]);
    });
    it('uploads the shared file once', async () => {
      out = [];
      const e = await sing(duet({}, 'x', 'x'));
      e.takes = [take(['a', 'b'])];
      const r = await finish(e);
      expect(r).toHaveLength(2);
      expect(net.put.mock.calls).toEqual([[r[0].id, wav, [r[1].id], expect.anything()]]);
    });
    it('waits until the server has the result', async () => {
      vi.useFakeTimers();
      try {
        const { ApiFail } = await import('@/lib/api');
        const e = await sing(duet());
        e.takes = [take(['a'])];
        net.saved.mockRejectedValueOnce(
          new ApiFail({ code: 'not_found', message: '', retryable: false }),
        );
        await finish(e);
        expect(net.put).not.toHaveBeenCalled();
        await vi.advanceTimersByTimeAsync(400);
        expect(net.put).toHaveBeenCalledTimes(1);
      } finally {
        vi.useRealTimers();
      }
    });
    it('sends an entry without a score for a song that is not scored', async () => {
      const e = await sing(duet({ scoring: false }));
      e.takes = [take(['a'])];
      const r = await finish(e);
      expect(r).toMatchObject([{ profile_id: 'a', score: null }]);
      expect(net.put).toHaveBeenCalledTimes(1);
    });
    it('does not score when the host turned scoring off', async () => {
      on({ recording: false, scoring: false });
      const e = await start();
      expect(e.loads[0].opts.scoring).toBe(false);
    });
  });

  describe('when the host changes the switches', () => {
    type Mics = { micAllowed: boolean; allowMics(fresh?: boolean): void; scored: boolean };
    const st = () => s as unknown as Mics,
      on = async (features: object) => {
        (await import('@/lib/state/session.svelte')).session.info = { features } as never;
      };
    const next = async () => {
      const q = { ...mkRoom().current!, id: 'q2' };
      room.room!.current = q;
      await s.open(q);
      await flush();
    };
    beforeEach(() => on({ microphone: true, scoring: true, recording: true }));
    afterEach(() => on({}));
    it('keeps scoring a song in progress, also after a retry, and sends the result', async () => {
      const e = await start();
      await on({ microphone: true, scoring: false });
      await s.open(room.current);
      expect(st().scored).toBe(true);
      s.retry();
      await flush();
      expect(e.loads.at(-1)!.opts.scoring).toBe(true);
      e.scores = [{ singer: e.loads[0].opts.singers[0], score: { coverage: 1, total: 88 } }];
      e.emit('ended', {});
      await flush();
      expect(sent.find((m) => m.type === 'finished')).toMatchObject({
        result: [{ score: { total: 88 } }],
      });
      await next();
      expect(st().scored).toBe(false);
      expect(e.loads.at(-1)!.opts.scoring).toBe(false);
    });
    it('does not start scoring in the middle of a song', async () => {
      await on({ microphone: true, scoring: false });
      const e = await start();
      await on({ microphone: true, scoring: true });
      s.retry();
      await flush();
      expect(e.loads.at(-1)!.opts.scoring).toBe(false);
      await next();
      expect(e.loads.at(-1)!.opts.scoring).toBe(true);
    });
    it('follows the switch while the song has not started', async () => {
      await start(mkRoom({ phase: 'ready' }));
      await on({ microphone: true, scoring: false });
      await s.open(room.current);
      expect(st().scored).toBe(false);
    });
    it('closes the microphones after the song, and opens them for the next one', async () => {
      const e = await start();
      await flush();
      e.set({ mics: [{ index: 0, label: '', status: 'on' as const }] });
      expect(e.micOptions.mics).toHaveLength(1);
      await on({ microphone: false, scoring: true });
      st().allowMics();
      s.retry();
      await flush();
      expect(st().micAllowed).toBe(true);
      expect(e.micOptions.mics).toHaveLength(1);
      await next();
      expect(st().micAllowed).toBe(false);
      expect(e.micOptions.mics).toEqual([]);
      e.set({ mics: [] });
      await on({ microphone: true, scoring: true });
      st().allowMics();
      expect(st().micAllowed).toBe(false);
      room.room!.phase = 'result';
      st().allowMics();
      await flush();
      expect(e.micOptions.mics).toHaveLength(1);
    });
    it('leaves the microphones of an online room alone, they belong to the singers', async () => {
      await on({ microphone: false, scoring: true });
      const r = mkRoom({
        is_local: false,
        mode: 'turns',
        current: {
          ...mkRoom().current!,
          singers: [{ ...who('a', 'a'), member_id: 'phone' }] as never,
        },
        members: [
          { id: 'phone', kind: 'remote', connected: true, order: 0, profile: { id: 'a' } },
          { id: 'm1', kind: 'singer', connected: true, order: 1, profile: { id: 'a' } },
        ] as never,
      });
      const e = await start(r);
      s.setup('singer');
      await flush();
      expect(st().micAllowed).toBe(true);
      expect(e.micOptions.mics).toHaveLength(1);
      s.recast();
      expect((s as unknown as { mute: boolean }).mute).toBe(true);
      e.set({ mics: [{ index: 0, label: '', status: 'on' as const }] });
      s.recast();
      expect(e.cast.at(-1)!.singers[0]).toMatchObject({ source: 'local', mic: 0, memberId: 'm1' });
      expect((s as unknown as { mute: boolean }).mute).toBe(false);
    });
    it('waits until the result of a skipped song is handed over', async () => {
      const e = await start();
      await on({ microphone: false, scoring: true });
      room.room!.phase = 'ready';
      room.room!.current = { ...mkRoom().current!, id: 'q2' };
      st().allowMics();
      expect(st().micAllowed).toBe(true);
      await s.open(room.current);
      expect(st().micAllowed).toBe(false);
      expect(e.loads.at(-1)!.src.song.id).toBe('s1');
    });
  });

  describe('after losing the connection', () => {
    const back = (position_ms: number, playing = true) => {
      const now = performance.timeOrigin + performance.now();
      room.online = true;
      s.follow({ ...room.transport!, position_ms, at: now, playing }, true);
    };
    const lose = async () => {
      const e = await start();
      e.playing = true;
      e.pos = 10_000;
      room.online = false;
      s.cut();
      e.pos = 16_000;
      sent.length = 0;
      return e;
    };
    it('keeps playing when the server returns the position where it stopped', async () => {
      const e = await lose();
      back(9400);
      expect(e.seeks).toEqual([]);
      expect(positions()).toMatchObject([{ position_ms: 16_000, playing: true }]);
      back(16_000);
      expect(e.seeks).toEqual([]);
    });
    it('follows a jump that someone asked for meanwhile', async () => {
      for (const to of [2000, 40_000]) {
        const e = await lose();
        back(to);
        expect(e.seeks).toHaveLength(1);
        expect(e.seeks[0]).toBeCloseTo(to, -2);
        s.dispose();
      }
    });
    it('follows a pause', async () => {
      const e = await lose();
      back(9400, false);
      expect(e.playing).toBe(false);
      expect(e.seeks[0]).toBe(9400);
    });
  });
});
