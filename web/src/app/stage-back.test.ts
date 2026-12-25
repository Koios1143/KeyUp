import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '@/lib/api/types';
vi.mock('@/lib/state/room.svelte', () => ({ room: { room: null, online: true, memberId: 'me' } }));
vi.mock('@/lib/state/toast.svelte', () => ({ toast: vi.fn() }));
import { room as real } from '@/lib/state/room.svelte';
import { stageBack } from './stage-back.svelte';

const room = real as unknown as { room: Room | null; online: boolean }, make = (x: object = {}) => ({ current: null, queue: [{ id: 'q' }], members: [{ id: 'me', kind: 'remote', connected: true }], ...x }) as unknown as Room;
let on: Map<string, () => void>;
beforeEach(() => { vi.useFakeTimers(); on = new Map(); vi.stubGlobal('innerWidth', 1280); vi.stubGlobal('document', { hidden: false, querySelector: () => null }); vi.stubGlobal('addEventListener', (e: string, f: () => void) => on.set(e, f)); vi.stubGlobal('removeEventListener', () => {}); vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} }); stageBack.set(true); room.room = make(); room.online = true; });
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });
describe('going back to the stage', () => {
  it('waits for 30 seconds without input', () => { const go = vi.fn(), off = stageBack.watch({ path: () => '/', go }); vi.advanceTimersByTime(29_000); on.get('pointermove')!(); vi.advanceTimersByTime(29_000); expect(go).not.toHaveBeenCalled(); vi.advanceTimersByTime(1500); expect(go).toHaveBeenCalledExactlyOnceWith('/stage'); off!(); });
  it('does nothing when switched off', () => { stageBack.set(false); expect(stageBack.watch({ path: () => '/', go: vi.fn() })).toBeUndefined(); expect(stageBack.ready('/')).toBe(false); });
  it('stays on pages with unsaved work', () => { for (const p of ['/', '/songs/x', '/songs/x/ranking', '/playlists', '/playlists/y', '/remote', '/room']) expect(stageBack.ready(p), p).toBe(true); for (const p of ['/import', '/settings', '/songs/x/edit', '/stage', '/me', '/setup']) expect(stageBack.ready(p), p).toBe(false); });
  it('needs a song, a wide screen and no other stage', () => {
    room.room = make({ queue: [] }); expect(stageBack.ready('/')).toBe(false); room.room = make({ members: [{ id: 'tv', kind: 'stage', connected: true }] }); expect(stageBack.ready('/')).toBe(false); room.room = make(); expect(stageBack.ready('/', false)).toBe(false);
  });
});
