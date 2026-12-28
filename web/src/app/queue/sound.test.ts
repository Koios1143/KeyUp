import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Room } from '@/lib/api/types';

const box = () => {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
  };
};
const mk = (o: Partial<Room>) =>
  ({
    code: '111111',
    is_local: true,
    members: [],
    queue: [],
    current: null,
    phase: 'idle',
    transport: { playing: false },
    ...o,
  }) as unknown as Room;
const local = () => mk({}),
  online = (code = '583021') => mk({ code, is_local: false }),
  song = { id: 's1', title: '歌' },
  want = { song, key: 2 };
type Opts = {
  wide?: boolean;
  outside?: boolean;
  native?: boolean;
  role?: string | null;
  rooms?: boolean;
  host?: string;
  /** The result after entering the new room */
  enter?: 'ok' | 'never' | 'refused';
};
async function setup(o: Opts = {}) {
  vi.resetModules();
  vi.stubGlobal('innerWidth', o.wide === false ? 375 : 1280);
  vi.stubGlobal('location', {
    hostname: o.host ?? 'sing.example.com',
    pathname: '/',
    search: '',
    href: 'https://sing.example.com/',
  });
  const { room } = await import('@/lib/state/room.svelte'),
    { session } = await import('@/lib/state/session.svelte'),
    { api } = await import('@/lib/api'),
    { listen } = await import('./sound.svelte');
  session.info = {
    host_name: '客廳',
    outside: !!o.outside,
    native_audio: o.native !== false,
    features: { online_rooms: o.rooms !== false },
  } as never;
  session.me =
    o.role === null
      ? null
      : ({ profile: { id: 'p', name: '小恩', role: o.role ?? 'member' } } as never);
  room.room = local();
  const enter = vi.spyOn(room, 'enter').mockImplementation((code) => {
    room.room = null;
    room.refused = null;
    if (!code) {
      room.room = local();
      return;
    }
    if (o.enter === 'refused') room.refused = 'room_full';
    else if (o.enter !== 'never') setTimeout(() => (room.room = online(code)), 300);
  });
  const enqueue = vi.spyOn(room, 'enqueue').mockReturnValue(true),
    create = vi.spyOn(api, 'createRoom').mockResolvedValue(online()),
    go = vi.fn(),
    host = vi.fn();
  listen.go = go;
  return { room, session, api, listen, enter, enqueue, create, go, host };
}
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('sessionStorage', box());
  vi.stubGlobal('localStorage', box());
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each<[string, Opts, boolean]>([
  ['a wide screen on the same network', {}, true],
  ['a wide screen outside', { outside: true }, true],
  ['a phone outside', { wide: false, outside: true }, true],
  ['a phone on the same network', { wide: false }, false],
  ['the host itself', { host: 'localhost' }, false],
  ['a host that plays in the browser', { native: false }, false],
])('%s', async (_, o, asks) => {
  const { listen, host } = await setup(o);
  listen.gate(want, host);
  expect(!!listen.now).toBe(asks);
  expect(host).toHaveBeenCalledTimes(asks ? 0 : 1);
});
it('asks nothing in an online room', async () => {
  const { listen, host, room } = await setup();
  room.room = online();
  listen.gate(want, host);
  expect(listen.now).toBeNull();
  expect(host).toHaveBeenCalledOnce();
});
it('the host’s speakers: goes on as usual and is remembered after a reload', async () => {
  let x = await setup();
  x.listen.gate(want, x.host);
  x.listen.there();
  expect(x.host).toHaveBeenCalledOnce();
  x.listen.gate(want, x.host);
  expect(x.host).toHaveBeenCalledTimes(2);
  expect(x.listen.now).toBeNull();
  x = await setup();
  x.listen.gate(want, x.host);
  expect(x.host).toHaveBeenCalledOnce();
  expect(x.create).not.toHaveBeenCalled();
  x.listen.forget();
  x.listen.gate(want, x.host);
  expect(x.listen.now).not.toBeNull();
});
it('closing the question adds nothing and asks again next time', async () => {
  const { listen, host } = await setup();
  listen.gate(want, host);
  listen.close();
  expect(host).not.toHaveBeenCalled();
  listen.gate(want, host);
  expect(listen.now).not.toBeNull();
});
it('this device: opens a room, waits for it, adds the song and opens the stage', async () => {
  const { listen, host, create, enter, enqueue, go, room, api } = await setup();
  listen.gate(want, host);
  void listen.here(want, host);
  await vi.advanceTimersByTimeAsync(100);
  expect(create).toHaveBeenCalledWith('小恩的房間', 'turns');
  expect(enter).toHaveBeenCalledWith('583021', { kind: 'remote' });
  expect([listen.busy, enqueue.mock.calls.length, go.mock.calls.length]).toEqual([true, 0, 0]);
  await vi.advanceTimersByTimeAsync(400);
  expect(enqueue).toHaveBeenCalledExactlyOnceWith(song, { key: 2 });
  expect(go).toHaveBeenCalledExactlyOnceWith('/stage');
  expect(host).not.toHaveBeenCalled();
  expect([listen.busy, listen.now]).toEqual([false, null]);
  // Requesting again after the room closed: do not ask again, and reuse the previous room if it
  // still exists
  room.room = local();
  const again = vi.spyOn(api, 'room').mockResolvedValue(online());
  listen.gate(want, host);
  await vi.advanceTimersByTimeAsync(500);
  expect(again).toHaveBeenCalledWith('583021');
  expect(create).toHaveBeenCalledOnce();
  expect(enqueue).toHaveBeenCalledTimes(2);
});
it.each([
  ['never', 11_000],
  ['refused', 100],
] as const)(
  'cannot reach the new room (%s): back to the old room with a reason and both choices',
  async (enter, ms) => {
    const x = await setup({ enter });
    x.listen.gate(want, x.host);
    void x.listen.here(want, x.host);
    await vi.advanceTimersByTimeAsync(ms);
    expect(x.enter).toHaveBeenLastCalledWith(null, { name: null, kind: 'remote' });
    expect(x.listen.error).toBeTruthy();
    expect(x.listen.now).not.toBeNull();
    expect([x.listen.busy, x.enqueue.mock.calls.length, x.go.mock.calls.length]).toEqual([
      false,
      0,
      0,
    ]);
    x.listen.there();
    expect(x.host).toHaveBeenCalledOnce();
  },
);
it('closing while it gets ready returns to the old room without a message', async () => {
  const x = await setup();
  void x.listen.here(want, x.host);
  await vi.advanceTimersByTimeAsync(60);
  x.listen.close();
  await vi.advanceTimersByTimeAsync(1000);
  expect(x.enter).toHaveBeenLastCalledWith(null, expect.anything());
  expect([
    x.enqueue.mock.calls.length,
    x.go.mock.calls.length,
    x.listen.now,
    x.listen.error,
  ]).toEqual([0, 0, null, null]);
});
it('single room: plays on the host without asking', async () => {
  const x = await setup({ rooms: false });
  x.listen.gate(want, x.host);
  expect([x.host.mock.calls.length, x.listen.now]).toEqual([1, null]);
});
it('online rooms are turned off while asking: says so and still offers the host', async () => {
  const x = await setup();
  x.listen.gate(want, x.host);
  x.session.info = { ...x.session.info!, features: { online_rooms: false } } as never;
  expect(x.listen.why).toBe('off');
  await x.listen.here(want, x.host);
  expect(x.create).not.toHaveBeenCalled();
  expect(x.listen.now).not.toBeNull();
  x.listen.there();
  expect(x.host).toHaveBeenCalledOnce();
});
it.each([null, 'guest'])('not a member (%s): signs in and carries on afterwards', async (role) => {
  const x = await setup({ role });
  x.listen.gate(want, x.host);
  expect(x.listen.why).toBe('sign_in');
  x.listen.signIn();
  expect(x.go).toHaveBeenCalledWith('/login?next=%2F');
  expect(x.listen.now).toBeNull();
  const y = await setup();
  y.listen.resume();
  await vi.advanceTimersByTimeAsync(500);
  expect(y.enqueue).toHaveBeenCalledExactlyOnceWith(song, { key: 2 });
  expect(y.go).toHaveBeenCalledWith('/stage');
  y.listen.resume();
  await vi.advanceTimersByTimeAsync(500);
  expect(y.enqueue).toHaveBeenCalledOnce();
});
it('coming back without signing in does nothing', async () => {
  const x = await setup({ role: null });
  x.listen.gate(want, x.host);
  x.listen.signIn();
  x.listen.resume();
  await vi.advanceTimersByTimeAsync(500);
  expect([x.create.mock.calls.length, x.listen.now]).toEqual([0, null]);
});
it('previews: other devices may listen while the host plays, unless their microphone is on', async () => {
  for (const [o, mic, hush] of [
    [{ outside: true }, 'off', false],
    [{}, 'off', false],
    [{}, 'on', true],
    [{ native: false }, 'off', true],
    [{ host: 'localhost' }, 'off', true],
  ] as const) {
    const { room } = await setup(o),
      { hushPreview } = await import('@/lib/state/where.svelte'),
      { rtc } = await import('@/lib/rtc');
    rtc.mic = mic;
    room.room = mk({
      current: { id: 'q' } as never,
      phase: 'singing',
      transport: { playing: true } as never,
    });
    expect(hushPreview()).toBe(hush);
  }
});
