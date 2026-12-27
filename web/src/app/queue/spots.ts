import type {
  ImportJob,
  PartySettings,
  Profile,
  QueueItem,
  Room,
  SearchHit,
} from '@/lib/api/types';
import { ready } from '@/pages/import/progress';
import { working } from './queue';

/** 還在準備的歌先佔著位置（`job_id`），輪到時會跳過，先唱後面可以唱的。 */
export const singable = (q: Pick<QueueItem, 'job_id'>) => !q.job_id;
/** 接下來會唱的那一首；全部都還在準備時是 undefined。 */
export const upNext = (queue: readonly QueueItem[]) => queue.find(singable);

/** 這個工作是不是在替這一項準備。 */
export const isFor = (q: QueueItem, j: Pick<ImportJob, 'id' | 'song_id'>) =>
  q.job_id === j.id || q.song.id === j.id || (!!j.song_id && q.song.id === j.song_id);
/** 網路上的這首歌是不是清單裡的這一項。網址會因為參數不同而不一樣，所以也比對網站上的編號。 */
export function isHit(q: QueueItem, h: SearchHit, job?: Pick<ImportJob, 'id' | 'song_id'> | null) {
  const s = q.song.source;
  return (
    (!!h.song_id && q.song.id === h.song_id) ||
    (!!job && isFor(q, job)) ||
    (!!s.url && s.url === h.url) ||
    (!!h.external_id && s.platform === h.platform && s.external_id === h.external_id)
  );
}
export type Spot = { /** 第幾首，0 是正在播放 */ at: number; item: QueueItem };
/** 符合的第一項。成績畫面時那首已經唱完，不算在播放。 */
export function spotIn(
  room: Pick<Room, 'current' | 'queue' | 'phase'> | null,
  is: (q: QueueItem) => boolean,
): Spot | null {
  if (!room) return null;
  if (room.current && room.phase !== 'result' && is(room.current))
    return { at: 0, item: room.current };
  const i = room.queue.findIndex(is);
  return i < 0 ? null : { at: i + 1, item: room.queue[i] };
}

export type Tone = 'ok' | 'dim' | 'ask' | 'bad';
/** 待唱清單裡的狀態。`mins` 是大約還要幾分鐘；`wait` 是正在等什麼，不是在處理。 */
export type Status = {
  kind:
    'ready' | 'checked' | 'checking' | 'preparing' | 'unsure' | 'no_lyrics' | 'hidden' | 'failed';
  tone: Tone;
  mins?: number;
  progress?: number;
  wait?: ImportJob;
};
const WAITS = ['waiting_for_gpu', 'downloading_model', 'waiting_for_host', 'waiting_for_models'];
/** 分鐘數寧可多估：工作的剩餘時間包含可以唱之後才做的部分。 */
export const minsOf = (ms: number | null | undefined) =>
  ms ? Math.max(1, Math.round(ms / 60_000)) : undefined;
export function statusOf(q: Pick<QueueItem, 'job_id' | 'song'>, j: ImportJob | undefined): Status {
  const s = q.song;
  if (q.job_id) {
    if (j?.state === 'failed') return { kind: 'failed', tone: 'bad' };
    return {
      kind: 'preparing',
      tone: 'dim',
      mins: minsOf(j?.eta_ms),
      progress: j?.progress,
      wait: j && WAITS.includes(j.state) ? j : undefined,
    };
  }
  if (s.hide_lyrics) return { kind: 'hidden', tone: 'ok' };
  // 先唱沒關係，歌詞與音高還在核對。
  if (j && working(j) && s.mode !== 'simple' && ready(j))
    return { kind: 'checking', tone: 'ok', progress: j.progress };
  if (s.quality.needs_review) return { kind: 'unsure', tone: 'ask' };
  if (!s.readiness.lyrics) return { kind: 'no_lyrics', tone: 'ok' };
  return {
    kind:
      s.mode !== 'simple' && s.quality.origin !== 'none' && s.quality.origin !== 'model'
        ? 'checked'
        : 'ready',
    tone: 'ok',
  };
}

/** 還可以點幾首，照伺服器的規則：整張清單的上限，以及每個人的上限。null 是不受限制。 */
export function leftFor(
  room:
    (Pick<Room, 'queue'> & { party: Pick<PartySettings, 'max_queue' | 'max_per_person'> }) | null,
  me: Pick<Profile, 'id' | 'role' | 'queue_limit'> | null | undefined,
  host: boolean,
): number | null {
  if (!room || host || me?.role === 'owner') return null;
  const own = me && me.role !== 'guest' ? me.queue_limit : null,
    each = own === 0 ? null : (own ?? room.party.max_per_person ?? null),
    all = room.party.max_queue ?? null;
  const mine = me ? room.queue.filter((q) => q.requested_by?.id === me.id).length : 0,
    rest = [
      each === null ? null : each - mine,
      all === null ? null : all - room.queue.length,
    ].filter((n) => n !== null);
  return rest.length ? Math.max(0, Math.min(...rest)) : null;
}
