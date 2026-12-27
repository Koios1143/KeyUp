import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '@/lib/api/types';
vi.mock('@/lib/state/room.svelte', () => ({ room: { room: null, online: true, memberId: 'me' } }));
vi.mock('@/lib/state/toast.svelte', () => ({ toast: vi.fn() }));
import { room as real } from '@/lib/state/room.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { stageBack } from './stage-back.svelte';

const room = real as unknown as { room: Room | null; online: boolean },
  make = (x: object = {}) =>
    ({
      phase: 'idle',
      transport: { playing: false },
      current: null,
      queue: [{ id: 'q' }],
      members: [{ id: 'me', kind: 'remote', connected: true }],
      ...x,
    }) as unknown as Room;
let on: Map<string, () => void>, dialog: boolean, path: string;
const start = () => {
  const go = vi.fn((p: string) => {
    path = p;
  });
  return { go, off: stageBack.watch({ path: () => path, go })! };
};
beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(toast).mockClear();
  on = new Map();
  dialog = false;
  path = '/';
  vi.stubGlobal('innerWidth', 1280);
  vi.stubGlobal('document', { hidden: false, querySelector: () => (dialog ? {} : null) });
  vi.stubGlobal('addEventListener', (e: string, f: () => void) => on.set(e, f));
  vi.stubGlobal('removeEventListener', () => {});
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
  stageBack.set(true);
  room.room = make();
  room.online = true;
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
describe('going back to the stage', () => {
  it('waits for 30 seconds without input', () => {
    const { go, off } = start();
    vi.advanceTimersByTime(29_000);
    on.get('pointermove')!();
    vi.advanceTimersByTime(29_000);
    expect(go).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1500);
    expect(go).toHaveBeenCalledExactlyOnceWith('/stage');
    off();
  });
  it('does nothing when switched off', () => {
    stageBack.set(false);
    expect(stageBack.watch({ path: () => '/', go: vi.fn() })).toBeUndefined();
    expect(stageBack.ready('/')).toBe(false);
  });
  it('stays on pages with unsaved work', () => {
    for (const p of [
      '/',
      '/songs/x',
      '/songs/x/ranking',
      '/playlists',
      '/playlists/y',
      '/queue',
      '/remote',
      '/room',
      '/me',
      '/import',
    ])
      expect(stageBack.ready(p), p).toBe(true);
    for (const p of ['/settings', '/songs/x/edit', '/stage', '/setup'])
      expect(stageBack.ready(p), p).toBe(false);
  });
  it('needs a song, a wide screen and no other stage', () => {
    room.room = make({ queue: [] });
    expect(stageBack.ready('/')).toBe(false);
    room.room = make({ members: [{ id: 'tv', kind: 'stage', connected: true }] });
    expect(stageBack.ready('/')).toBe(false);
    room.room = make();
    expect(stageBack.ready('/', false)).toBe(false);
  });
  it('goes at once when a phone adds a song and nobody is at this computer', () => {
    room.room = make({ queue: [] });
    const { go, off } = start();
    vi.advanceTimersByTime(6000);
    room.room = make();
    vi.advanceTimersByTime(600);
    expect(go).toHaveBeenCalledExactlyOnceWith('/stage');
    off();
  });
  it('warns somebody who is using the computer, who may stay', () => {
    room.room = make({ queue: [] });
    const { go, off } = start();
    vi.advanceTimersByTime(6000);
    on.get('pointermove')!();
    room.room = make();
    vi.advanceTimersByTime(4000);
    expect(toast).toHaveBeenCalledOnce();
    expect(go).not.toHaveBeenCalled();
    (vi.mocked(toast).mock.calls[0][2] as { run: () => void }).run();
    vi.advanceTimersByTime(3000);
    room.room = make({ queue: [{ id: 'q' }, { id: 'r' }] });
    vi.advanceTimersByTime(8000);
    expect(go).not.toHaveBeenCalled();
    off();
  });
  it('leaves after the warning otherwise', () => {
    room.room = make({ queue: [] });
    const { go, off } = start();
    vi.advanceTimersByTime(6000);
    on.get('pointermove')!();
    room.room = make();
    vi.advanceTimersByTime(6000);
    expect(go).toHaveBeenCalledOnce();
    off();
  });
  it('waits for a dialog and ignores songs added while another one plays', () => {
    room.room = make({ queue: [] });
    const { go, off } = start();
    vi.advanceTimersByTime(6000);
    dialog = true;
    room.room = make();
    vi.advanceTimersByTime(20_000);
    expect(go).not.toHaveBeenCalled();
    dialog = false;
    vi.advanceTimersByTime(6000);
    expect(go).toHaveBeenCalledOnce();
    off();
    path = '/';
    const x = { phase: 'singing', transport: { playing: true }, current: { id: 'c' }, queue: [] };
    room.room = make(x);
    const b = start();
    vi.advanceTimersByTime(6000);
    on.get('keydown')!();
    room.room = make({ ...x, queue: [{ id: 'n' }] });
    vi.advanceTimersByTime(8000);
    expect(b.go).not.toHaveBeenCalled();
    b.off();
  });
});
