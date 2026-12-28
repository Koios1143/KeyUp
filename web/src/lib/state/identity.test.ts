import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '../api/types';

class FakeWs {
  static OPEN = 1;
  static all: FakeWs[] = [];
  readyState = 0;
  sent: { type: string; token?: string | null; room?: string | null; name?: string | null }[] = [];
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: { code: number; reason: string }) => void;
  client: string;
  constructor(url: URL) {
    this.client = url.searchParams.get('client')!;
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
  get(m: unknown) {
    this.onmessage!({ data: JSON.stringify(m) });
  }
}
const mk = (code: string) =>
  ({ code, is_local: true, members: [{ id: 'm1', kind: 'remote' }], queue: [] }) as unknown as Room;
const auth = (id: string) =>
  ({ token: `t-${id}`, me: { profile: { id, role: 'member' }, ui: {}, favorites: [] } }) as never;
const last = () => FakeWs.all.at(-1)!,
  hello = (w: FakeWs) => w.sent.find((x) => x.type === 'hello');

describe('identity of the connection', () => {
  let session: (typeof import('./session.svelte'))['session'],
    room: (typeof import('./room.svelte'))['room'],
    socket: (typeof import('./socket'))['socket'],
    logout: (status?: number) => void,
    fail: () => void,
    asked: (string | null)[];
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.resetModules();
    FakeWs.all = [];
    asked = [];
    const store = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
      removeItem: (k: string) => void store.delete(k),
    });
    vi.stubGlobal('location', { href: 'http://x.test/', pathname: '/me' });
    vi.stubGlobal('WebSocket', FakeWs);
    vi.stubGlobal('fetch', (_u: string, o: { headers: Record<string, string> }) => {
      asked.push(o.headers.authorization ?? null);
      return new Promise((r, no) => {
        logout = (status = 204) =>
          r(
            new Response(
              status === 204
                ? null
                : JSON.stringify({
                    code: status === 401 ? 'unauthorized' : 'internal',
                    message: '',
                    retryable: false,
                  }),
              { status },
            ),
          );
        fail = () => no(new TypeError('offline'));
      });
    });
    ({ session } = await import('./session.svelte'));
    ({ room } = await import('./room.svelte'));
    ({ socket } = await import('./socket'));
    vi.spyOn((await import('./prefs.svelte')).prefs, 'replace').mockImplementation(() => {});
    socket.hello.room = '111111';
    room.start();
    last().open();
    last().get({ type: 'welcome', member_id: 'm1', room: mk('111111') });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('signing in reconnects as the same member with the new token', () => {
    const a = last();
    session.signIn(auth('p'));
    expect(a.readyState).toBe(3);
    last().open();
    expect(last()).not.toBe(a);
    expect(last().client).toBe(a.client);
    expect(hello(last())).toMatchObject({ token: 't-p', room: '111111' });
  });
  it('signing out ends the old connection first, then returns as nobody with a new code', async () => {
    session.signIn(auth('p'));
    const a = last();
    a.open();
    a.get({ type: 'welcome', member_id: 'm1', room: mk('111111') });
    const n = FakeWs.all.length,
      out = session.signOut();
    expect(a.readyState).toBe(3);
    expect(room.room).toBeNull();
    expect(asked).toEqual(['Bearer t-p']);
    // An old connection closed after the server revoked the sign-in, or late messages on it, must
    // not bring the old identity back.
    a.onclose!({ code: 1001, reason: '' });
    a.get({ type: 'room_state', room: mk('999999') });
    vi.advanceTimersByTime(20_000);
    expect(FakeWs.all.length).toBe(n);
    expect(room.room).toBeNull();
    logout();
    await out;
    expect(FakeWs.all.length).toBe(n + 1);
    last().open();
    expect(last().client).not.toBe(a.client);
    expect(hello(last())).toMatchObject({ token: null, name: null, room: '111111' });
    expect(localStorage.getItem('kara_token')).toBeNull();
  });
  it('stays signed in when the server did not end the login, and says so', async () => {
    session.signIn(auth('p'));
    last().open();
    for (const answer of [() => fail(), () => logout(503)]) {
      const old = last(),
        out = session.signOut();
      expect(old.readyState).toBe(3);
      answer();
      expect(await out).toBe(false);
      expect(session.me?.profile.id).toBe('p');
      expect(localStorage.getItem('kara_token')).toBe('t-p');
      expect(last()).not.toBe(old);
      last().open();
      expect(hello(last())!.token).toBe('t-p');
    }
    const out = session.signOut();
    logout();
    expect(await out).toBe(true);
    expect(session.me).toBeNull();
    expect(localStorage.getItem('kara_token')).toBeNull();
  });
  it('a login that has already ended counts as signed out', async () => {
    session.signIn(auth('p'));
    const out = session.signOut();
    logout(401);
    expect(await out).toBe(true);
    expect(session.me).toBeNull();
    expect(localStorage.getItem('kara_token')).toBeNull();
  });
  it('switching to another account is a different person', () => {
    session.signIn(auth('p'));
    const a = last();
    session.signIn(auth('q'));
    expect(last().client).not.toBe(a.client);
    last().open();
    expect(hello(last())!.token).toBe('t-q');
  });
  it('follows a new room code when reconnecting and after a reload', () => {
    last().get({ type: 'room_state', room: mk('222222') });
    expect(JSON.parse(localStorage.getItem('kara_room')!).code).toBe('222222');
    last().onclose!({ code: 1006, reason: '' });
    vi.advanceTimersByTime(1000);
    last().open();
    expect(hello(last())!.room).toBe('222222');
  });
  it('stays out after being removed, whoever signs in', () => {
    last().onclose!({ code: 4403, reason: 'removed_from_room' });
    const n = FakeWs.all.length;
    session.signIn(auth('p'));
    expect(FakeWs.all.length).toBe(n);
  });
});
