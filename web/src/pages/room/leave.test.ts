import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Room } from '@/lib/api/types';

class FakeWs {
  static OPEN = 1;
  static all: FakeWs[] = [];
  readyState = 0;
  sent: { type: string; room?: string | null }[] = [];
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: { code: number; reason: string }) => void;
  constructor() {
    FakeWs.all.push(this);
  }
  open() {
    this.readyState = 1;
    this.onopen!();
  }
  send(x: string) {
    this.sent.push(JSON.parse(x));
  }
  close() {
    this.readyState = 3;
  }
  welcome() {
    this.onmessage!({
      data: JSON.stringify({
        type: 'welcome',
        member_id: 'm1',
        room: { code: '111111', is_local: true, members: [], queue: [] } as unknown as Room,
      }),
    });
  }
}
const setup = async () => {
  vi.resetModules();
  vi.spyOn((await import('@/lib/state/prefs.svelte')).prefs, 'replace').mockImplementation(
    () => {},
  );
  return {
    room: (await import('@/lib/state/room.svelte')).room,
    session: (await import('@/lib/state/session.svelte')).session,
    socket: (await import('@/lib/state/socket')).socket,
  };
};
const box = () => {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
  };
};
beforeEach(() => {
  FakeWs.all = [];
  vi.useFakeTimers();
  vi.stubGlobal('addEventListener', () => {});
  vi.stubGlobal('localStorage', box());
  vi.stubGlobal('sessionStorage', box());
  vi.stubGlobal('location', { href: 'http://x.test/', pathname: '/room' });
  vi.stubGlobal('WebSocket', FakeWs);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('離開本機房間後，等待、重新整理或讀到登入資料都不會自動回來', async () => {
  let { room, socket } = await setup(),
    dropped = 0;
  room.ondropped = () => {
    dropped++;
  };
  socket.hello.room = '111111';
  room.start();
  const a = FakeWs.all[0];
  a.open();
  a.welcome();
  expect(room.room?.code).toBe('111111');
  room.leave();
  expect([a.readyState, room.room, room.refused, room.online, dropped]).toEqual([
    3,
    null,
    'left',
    false,
    1,
  ]);
  a.onclose!({ code: 1001, reason: '' });
  vi.advanceTimersByTime(30_000);
  expect(FakeWs.all).toHaveLength(1);
  const again = await setup();
  room = again.room;
  room.start();
  again.session.signIn({
    token: 't',
    me: { profile: { id: 'p', role: 'guest' }, ui: {}, favorites: [] },
  } as never);
  again.socket.reconnect({ kind: 'remote' });
  vi.advanceTimersByTime(30_000);
  expect([FakeWs.all.length, room.refused, room.room]).toEqual([1, 'left', null]);
  room.comeBack();
  const b = FakeWs.all[1];
  b.open();
  b.welcome();
  expect(b.sent[0]).toMatchObject({ type: 'hello', room: '111111' });
  expect([room.refused, room.room?.code, room.online]).toEqual([null, '111111', true]);
  ({ room } = await setup());
  room.start();
  expect(FakeWs.all).toHaveLength(3);
  expect(room.refused).toBeNull();
});
it('離開後用房號加入，重新整理會照常連線', async () => {
  let { room } = await setup();
  room.start();
  FakeWs.all[0].open();
  FakeWs.all[0].welcome();
  room.leave();
  room.enter('111111');
  FakeWs.all[1].open();
  FakeWs.all[1].welcome();
  expect(room.refused).toBeNull();
  ({ room } = await setup());
  room.start();
  expect(FakeWs.all).toHaveLength(3);
});
it('離開後點歌會自動回到房間，並送出這首歌', async () => {
  const { room } = await setup();
  room.start();
  FakeWs.all[0].open();
  FakeWs.all[0].welcome();
  room.leave();
  expect(room.enqueue({ id: 's1', title: '歌' })).toBe(true);
  const b = FakeWs.all[1];
  b.open();
  b.welcome();
  expect(room.refused).toBeNull();
  expect(b.sent).toContainEqual(expect.objectContaining({ type: 'enqueue', song_id: 's1' }));
});
it('離開後點歌要等房間狀態回來，才決定要不要開舞台', async () => {
  vi.stubGlobal('innerWidth', 1280);
  vi.doMock('@/app/router.svelte', () => ({ go: () => {} }));
  const { room } = await setup(),
    { addSong } = await import('@/pages/remote/add');
  room.start();
  FakeWs.all[0].open();
  FakeWs.all[0].welcome();
  room.leave();
  const stage = vi.fn();
  addSong({ id: 's1', title: '歌', readiness: { playable: true } } as never, {}, stage);
  expect(stage).not.toHaveBeenCalled();
  const b = FakeWs.all[1];
  b.open();
  b.welcome();
  vi.advanceTimersByTime(60);
  expect(stage).toHaveBeenCalledOnce();
  expect(b.sent.filter((x) => x.type === 'enqueue')).toHaveLength(1);
});
