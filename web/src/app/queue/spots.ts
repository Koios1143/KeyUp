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

/**
 * Songs still being prepared hold their place (`job_id`) and are skipped when their turn comes,
 * singing the ready ones behind them first.
 */
export const singable = (q: Pick<QueueItem, 'job_id'>) => !q.job_id;
/** The song that will be sung next; undefined when all are still being prepared. */
export const upNext = (queue: readonly QueueItem[]) => queue.find(singable);

/** Whether this job is preparing this item. */
export const isFor = (q: QueueItem, j: Pick<ImportJob, 'id' | 'song_id'>) =>
  q.job_id === j.id || q.song.id === j.id || (!!j.song_id && q.song.id === j.song_id);
/**
 * Whether this web song is this item in the queue. URLs differ with parameters, so the id on the
 * site is compared too.
 */
export function isHit(q: QueueItem, h: SearchHit, job?: Pick<ImportJob, 'id' | 'song_id'> | null) {
  const s = q.song.source;
  return (
    (!!h.song_id && q.song.id === h.song_id) ||
    (!!job && isFor(q, job)) ||
    (!!s.url && s.url === h.url) ||
    (!!h.external_id && s.platform === h.platform && s.external_id === h.external_id)
  );
}
export type Spot = { /** Position in the queue; 0 is now playing */ at: number; item: QueueItem };
/**
 * The first matching item. On the score screen that song has finished and does not count as
 * playing.
 */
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
/**
 * State in the queue. `mins` is roughly how many minutes remain; `wait` is what it is waiting for
 * when not processing.
 */
export type Status = {
  kind:
    'ready' | 'checked' | 'checking' | 'preparing' | 'unsure' | 'no_lyrics' | 'hidden' | 'failed';
  tone: Tone;
  mins?: number;
  progress?: number;
  wait?: ImportJob;
};
const WAITS = ['waiting_for_gpu', 'downloading_model', 'waiting_for_host', 'waiting_for_models'];
/**
 * Rather overestimate the minutes: a job's remaining time includes work done after the song is
 * ready to sing.
 */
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
  // It is fine to sing already; lyrics and pitch are still being checked.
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

/**
 * How many more songs can be requested, by the server's rules: the whole queue limit and the
 * per-person limit. null means unlimited.
 */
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
