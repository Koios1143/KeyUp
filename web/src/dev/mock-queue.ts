/** 待唱清單與歌單的示範行為，規則照 kara-server rooms/state.rs。網址加 ?locked（暫停點歌）、?openparty（開放訪客插播與排序）、?busy（處理中的歌與有重複的歌單）、?nohistory、?longq（60 首）。搭配 ?guest 看訪客權限。 */
import { api } from '@/lib/api';
import type { ClientMessage, ErrorCode, ImportJob, Me, Profile, QueueItem, ServerMessage, Song } from '@/lib/api/types';
import { queueCan, type Why } from '@/app/queue/queue';
import { room } from '@/lib/state/room.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { t } from '@/lib/i18n';

const Q = new URLSearchParams(location.search);
type Make = (i: number, who: Profile) => QueueItem;
let songs: Song[] = [], me: Me, make: Make, undo: QueueItem[][] = [], n = 0;

function emit(m: ServerMessage) { for (const h of (socket as unknown as { handlers: Map<string, Set<(m: ServerMessage) => void>> }).handlers.get(m.type) ?? []) h(m); }
function refuse(code: ErrorCode) { for (const f of (room as unknown as { watchers: Set<(c: string) => void> }).watchers) f(code); toast(t(`error.${code}`), 'bad'); return true; }
const plain = <T>(x: T): T => JSON.parse(JSON.stringify(x));

function insert(song: Song, key: number | null, next: boolean): ErrorCode | null {
  const x = room.room!, can = queueCan(x, room.memberId, true); if (can.add === 'locked') return 'queue_locked'; if (can.add) return 'forbidden';
  if (song.away) { setTimeout(() => { Object.assign(song, { away: false, readiness: { ...song.readiness, playable: true } }); insert(song, key, next); }, 4000); return null; }
  if (!song.readiness.playable) return 'song_not_ready'; if (!x.party.allow_duplicates && x.queue.some((q) => q.song.id === song.id)) return 'queue_duplicate';
  if (next && can.insert) return 'forbidden';
  const it: QueueItem = { ...make(0, me.profile), id: `n${++n}`, song, key: key ?? 0 }; if (next) x.queue.unshift(it); else x.queue.push(it); return null;
}
/** 回傳 false 代表交給原本的處理。 */
export function queueSend(m: ClientMessage): boolean {
  const x = room.room; if (!x) return false; const can = queueCan(x, room.memberId, true), at = (id: string) => x.queue.findIndex((q) => q.id === id);
  const remember = () => { undo.push(plain(x.queue)); undo = undo.slice(-20); x.can_undo = true; }, no = (w: Why | null) => !!w;
  switch (m.type) {
    case 'enqueue': { const e = insert(songs.find((s) => s.id === m.song_id)!, m.key, m.next); return e ? refuse(e) : true; }
    case 'enqueue_playlist': void api.playlist(m.playlist_id).then((l) => { let list = l.items.filter((i) => i.song?.readiness.playable || i.song?.away); if (m.shuffle) list = list.toSorted(() => Math.random() - 0.5); let ok = 0, last: ErrorCode | null = null; for (const i of list) { const e = insert(i.song!, i.key ?? null, false); if (e) last = e; else ok++; } if (!ok) refuse(last ?? 'song_not_ready'); }); return true;
    case 'dequeue': { const i = at(m.item_id); if (i < 0) return refuse('not_found'); if (can.remove(x.queue[i])) return refuse('forbidden'); remember(); x.queue.splice(i, 1); return true; }
    case 'move_item': { if (no(can.reorder)) return refuse('forbidden'); const i = at(m.item_id); if (i < 0) return refuse('not_found'); remember(); const [it] = x.queue.splice(i, 1); x.queue.splice(m.index, 0, it); return true; }
    case 'play_now': { if (no(can.playNow)) return refuse('forbidden'); const i = at(m.item_id); if (i < 0) return refuse('not_found'); const [it] = x.queue.splice(i, 1); if (x.current) x.history.unshift({ item: x.current, skipped: true, finished_at: Date.now(), performances: [] }); x.current = it; x.phase = 'singing'; x.transport = { ...x.transport, playing: true, position_ms: 0, at: Date.now(), key: it.key, rate: it.rate }; return true; }
    case 'shuffle_queue': if (no(can.reorder)) return refuse('forbidden'); remember(); x.queue = x.queue.toSorted(() => Math.random() - 0.5); return true;
    case 'clear_queue': if (no(can.clear)) return refuse('forbidden'); remember(); x.queue = []; return true;
    case 'undo_queue': { const old = undo.pop(); if (!old) return refuse('not_found'); x.queue = [...old, ...x.queue.filter((q) => !old.some((o) => o.id === q.id))]; x.can_undo = undo.length > 0; return true; }
    case 'lock_queue': if (no(can.lock)) return refuse('forbidden'); x.queue_locked = m.on; return true;
    case 'save_queue': { if (no(can.save)) return refuse('forbidden'); const items = m.history ? x.history.map((h) => h.item).toReversed() : x.queue, uniq = [...new Map(items.map((q) => [q.song.id, q])).values()]; void (async () => { const l = await api.createPlaylist({ name: m.name, shared: false, collaborative: false }); for (const q of uniq) await api.addToPlaylist(l.id, q.song.id, q.key || null); emit({ type: 'playlist_changed', playlist_id: l.id }); })(); return true; }
    case 'update_item': { const q = [x.current, ...x.queue].find((y) => y?.id === m.item_id); if (!q) return refuse('not_found'); if (can.edit(q)) return refuse('forbidden'); if (m.key != null) q.key = m.key; if (m.rate != null) q.rate = m.rate; if (m.scoring != null) q.scoring = m.scoring; if (m.singers) q.singers = m.singers; return true; }
    default: return false;
  }
}
export function setupQueue(s: Song[], p: Profile[], who: Me, item: Make) {
  songs = s; me = who; make = item; const r = room.room!, now = Date.now();
  if (!Q.has('nohistory')) r.history = [[10, 1, 0], [4, 2, 0], [15, 0, 1], [6, 0, 0]].map(([i, w, cut], k) => ({ item: { ...item(i, p[w]), id: `h${i}`, key: k === 1 ? 2 : 0 }, skipped: !!cut, finished_at: now - (k + 1) * 288000, performances: [] }));
  if (Q.has('locked')) r.queue_locked = true;
  if (Q.has('openparty')) Object.assign(r.party, { can_insert: 'everyone', can_reorder: 'everyone', can_skip: 'everyone' });
  if (Q.has('longq')) r.queue = Array.from({ length: 60 }, (_, i) => ({ ...item(i % s.length, p[i % 3]), id: `l${i}` }));
  if (Q.has('busy')) {
    r.queue.push({ ...item(9, p[0]), id: 'q9' }); Object.assign(r.queue[0], { key: -2, rate: 1.1, scoring: false });
    setTimeout(async () => {
      await api.importSong({ source: { type: 'url', url: 'https://example.com/3' }, mode: 'simple', temporary: true });
      await api.importBatch([5, 11].map((i) => ({ source: { type: 'url', url: `https://example.com/b${i}` }, title: s[i].title, artist: s[i].artist, mode: 'full', temporary: false })), 'pl1'); await api.addToPlaylist('pl1', 'song1'); await api.addToPlaylist('pl1', 'song3', -2);
      emit({ type: 'playlist_changed', playlist_id: 'pl1' });
      setInterval(async () => { for (const j of (await api.imports()) as ImportJob[]) emit({ type: 'job', job: j }); }, 1500);
    }, 0);
  }
}
