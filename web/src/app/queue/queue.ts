import type {
  HistoryItem,
  ImportJob,
  Line,
  MicConfig,
  Part,
  Profile,
  QueueItem,
  Room,
  SingerSlot,
  Song,
} from '@/lib/api/types';
import { t } from '@/lib/i18n';
import { EACH as PARTS } from '@/lib/take/plan';
import { levelOf, permissions, type PartyRule } from '@/pages/remote/permissions';

/**
 * Between two songs: the countdown (the party rule start_countdown_s) plus the score screen
 * (show_result_ms).
 */
const READY_MS = 4000,
  RESULT_MS = 12000;

/** How long this song will actually play, with speed taken into account. */
export function playMs(q: Pick<QueueItem, 'song' | 'rate'>) {
  return q.song.duration_ms / (q.rate || 1);
}
export type Plan = { starts: Record<string, number>; end: number; total: number };
/**
 * The expected start time of each song. `left` is the milliseconds remaining in the current one, 0
 * if nothing is playing. Songs still being prepared are skipped and have no known start; they only
 * count toward the total length.
 */
export function schedule(
  queue: QueueItem[],
  now: number,
  left: number,
  resultMs = RESULT_MS,
  readyMs = READY_MS,
): Plan {
  let t = now + left,
    busy = left > 0,
    total = 0;
  const starts: Record<string, number> = {};
  for (const q of [...queue.filter((x) => !x.job_id), ...queue.filter((x) => x.job_id)]) {
    t += (busy ? resultMs : 0) + readyMs;
    if (!q.job_id) starts[q.id] = t;
    const ms = playMs(q);
    t += ms;
    total += ms;
    busy = true;
  }
  return { starts, end: t, total };
}
/** How much of the current song remains. The score screen counts as ended. */
export function leftMs(room: Room | null, position: number) {
  const c = room?.current;
  if (!c || room.phase === 'result' || room.phase === 'idle') return 0;
  return Math.max(0, c.song.duration_ms - position) / (c.rate || 1);
}
export const singerNames = (q: QueueItem) =>
  q.singers
    .map((s) => s.profile?.name)
    .filter(Boolean)
    .join(t('common.sep.and')) ||
  q.requested_by?.name ||
  '';

/** At most four singing together, eight in a relay. */
export const maxSingers = (relay: boolean) => (relay ? 8 : 4);
/**
 * Add or remove one singer; keep at least one and at most `max`. Returns null when nothing changes.
 */
export function toggleSinger(
  list: SingerSlot[],
  p: Profile,
  member: string | null,
  max = 4,
  keep = false,
): SingerSlot[] | null {
  const now = list.filter((s) => s.profile),
    has = now.some((s) => s.profile?.id === p.id);
  // After a removal, shift the others forward, or part A would be left with no singer. In a relay
  // (`keep`), everyone keeps their own, so manually assigned lines do not change singers
  if (has) {
    const left = now.filter((s) => s.profile?.id !== p.id),
      order = left.map((s) => s.part).sort();
    return keep && left.length > 1
      ? left
      : left.length
        ? left.map((s) => ({ ...s, part: PARTS[order.indexOf(s.part)] }))
        : null;
  }
  if (now.length >= max) return null;
  return [
    ...now,
    {
      part: PARTS.find((x) => !now.some((s) => s.part === x)) ?? 'a',
      profile: p,
      mic_id: sharesMic(now) ? now[0].mic_id : null,
      member_id: member,
    },
  ];
}
/**
 * Replace position `at` with another person, keeping part and microphone; `at` equal to the number
 * of singers adds one. If that person is already singing, the two swap. Returns null when nothing
 * changes.
 */
export function putSinger(
  list: SingerSlot[],
  at: number,
  p: Profile,
  member: string | null,
  mics: MicConfig[],
  max = 4,
): SingerSlot[] | null {
  const now = list.filter((s) => s.profile),
    from = now.findIndex((s) => s.profile?.id === p.id);
  if (from === at || (at >= now.length && (from >= 0 || now.length >= max))) return null;
  if (at >= now.length) return toggleSinger(now, p, member, max);
  const phone = (id?: string | null) => mics.some((m) => m.id === id && m.device_id === 'external');
  if (from >= 0 && (phone(now[at].mic_id) || phone(now[from].mic_id)))
    return now.map((s, i) =>
      i === at
        ? { ...s, profile: p, member_id: member, mic_id: null }
        : i === from
          ? { ...s, profile: now[at].profile, member_id: now[at].member_id, mic_id: null }
          : s,
    );
  if (from >= 0)
    return now.map((s, i) =>
      i === at
        ? { ...s, profile: p, member_id: member }
        : i === from
          ? { ...s, profile: now[at].profile, member_id: now[at].member_id }
          : s,
    );
  // A phone belongs only to its owner; if the newcomer has their own microphone use it, assigned by
  // the server
  const keep =
    sharesMic(now) ||
    (!phone(now[at].mic_id) && !mics.some((m) => m.enabled && m.profile_id === p.id));
  return now.map((s, i) =>
    i === at ? { ...s, profile: p, member_id: member, mic_id: keep ? s.mic_id : null } : s,
  );
}
/**
 * Swap microphones when two people each hold one. Phones belong to their owners and cannot be
 * swapped.
 */
export function swapMics(l: SingerSlot[], mics: MicConfig[]): SingerSlot[] | null {
  const [a, b] = l;
  if (
    l.length !== 2 ||
    !a.mic_id ||
    !b.mic_id ||
    a.mic_id === b.mic_id ||
    l.some((s) => mics.find((m) => m.id === s.mic_id)?.device_id === 'external')
  )
    return null;
  return [
    { ...a, mic_id: b.mic_id },
    { ...b, mic_id: a.mic_id },
  ];
}
/**
 * Two or more singers assigned the same microphone: only one voice is captured and all get the same
 * score. The condition is the same as on the stage.
 */
export const sharesMic = (l: SingerSlot[]) =>
  l.length > 1 && !!l[0].mic_id && l.every((s) => s.mic_id === l[0].mic_id);
/**
 * When on, all use one: first one already assigned, then one bound to one of them, finally the
 * first. When off, only the first person keeps theirs and the server reassigns the others. Returns
 * null when there is no microphone.
 */
export function shareMic(l: SingerSlot[], on: boolean, mics: MicConfig[]): SingerSlot[] | null {
  if (!on) return l.map((s, i) => (i ? { ...s, mic_id: null } : s));
  const list = mics.filter((m) => m.enabled),
    one =
      list.find((m) => l.some((s) => s.mic_id === m.id)) ??
      list.find((m) => m.profile_id && l.some((s) => s.profile?.id === m.profile_id)) ??
      list[0];
  return one ? l.map((s) => ({ ...s, mic_id: one.id })) : null;
}
/**
 * People who can be chosen: those connected to the room, those already chosen, and guests added on
 * the host.
 */
export function peopleOf(
  room: Room | null,
  singers: readonly SingerSlot[],
  guests: readonly Profile[],
) {
  const m = new Map<string, { p: Profile; member: string | null }>();
  for (const x of room?.members ?? [])
    if (x.connected && x.kind !== 'viewer' && x.profile && !m.has(x.profile.id))
      m.set(x.profile.id, { p: x.profile, member: x.id });
  for (const s of singers)
    if (s.profile && !m.has(s.profile.id))
      m.set(s.profile.id, { p: s.profile, member: s.member_id ?? null });
  for (const p of guests) if (!m.has(p.id)) m.set(p.id, { p, member: null });
  return [...m.values()];
}
/** Lines take turns; shown this way until the server returns an assignment. */
export function alternate(lines: readonly Pick<Line, 'background'>[], parts: readonly Part[]) {
  let n = -1;
  return lines
    .map((l) => (l.background ? parts[Math.max(0, n) % parts.length] : parts[++n % parts.length]))
    .join('');
}
/**
 * Give the selected lines to `who` (a part letter, or `*` for together). Background harmonies
 * follow the singer of the previous line.
 */
export function assign(
  plan: string,
  lines: readonly Pick<Line, 'background'>[],
  sel: ReadonlySet<number>,
  who: string,
) {
  const out = [...plan];
  lines.forEach((l, i) => {
    if (sel.has(i)) out[i] = who;
    else if (l.background && sel.has(i - 1)) out[i] = who === '*' ? out[i] : who;
  });
  return out.join('');
}
/**
 * Whether this person's recording choice can be changed, by the same rules as the server: anyone
 * can opt others out, only the person themselves can turn it back on; people without a phone use
 * the host's screen.
 */
export function mayRecord(
  room: Room | null,
  member: string | null,
  item: QueueItem,
  who: string,
  me: string | undefined,
  on: boolean,
  fixed: boolean,
) {
  if (who === me) return item.singers.some((s) => s.profile?.id === who);
  if (!on) return !fixed;
  return (
    !!room?.is_local &&
    room.members.find((m) => m.id === member)?.kind === 'stage' &&
    !room.members.some((m) => m.connected && m.id !== member && m.profile?.id === who)
  );
}
/**
 * Requesting again: the same person keeps the last key, a different person gets a new suggestion.
 */
export const againKey = (h: HistoryItem, me: string | undefined) =>
  me && h.item.singers.length === 1 && h.item.singers[0].profile?.id === me ? h.item.key : null;

export const canScore = (s: Song) => s.mode !== 'simple' && s.readiness.melody;

export type Why =
  | 'viewer'
  | 'offline'
  | 'item'
  | 'remove'
  | 'insert'
  | 'skip'
  | 'reorder'
  | 'clear'
  | 'lock'
  | 'save';
export type QueueCan = {
  /** Watch only, or not connected */
  view: Why | null;
  /** Reorder and shuffle */
  reorder: Why | null;
  clear: Why | null;
  lock: Why | null;
  insert: Why | null;
  playNow: Why | null;
  save: Why | null;
  /** Request songs; 'locked' means requests are paused */
  add: Why | 'locked' | null;
  edit: (q: QueueItem) => Why | null;
  remove: (q: QueueItem) => Why | null;
};
/** The same rules as kara-server rooms/state.rs. null means allowed, otherwise the reason. */
export function queueCan(room: Room | null, me: string | null, online: boolean): QueueCan {
  const c = permissions(room, me),
    self = room?.members.find((m) => m.id === me),
    view: Why | null =
      !online || !room || !self ? 'offline' : self.kind === 'viewer' ? 'viewer' : null;
  const role = self?.profile?.role,
    need = (rule: PartyRule, why: Why) => view ?? (c.may(rule) ? null : why),
    insert = need('can_insert', 'insert');
  return {
    view,
    reorder: need('can_reorder', 'reorder'),
    clear: need('can_clear', 'clear'),
    lock: need('can_lock', 'lock'),
    // When it would cut off the song being sung or the score screen, skip permission is needed too.
    insert,
    playNow: insert ?? (room?.phase !== 'idle' && !c.disrupt ? 'skip' : null),
    save: view ?? (role && role !== 'guest' ? null : 'save'),
    // While paused, guests always have to wait, even if the rule lets everyone pause requests.
    add: view ?? (room?.queue_locked && !(c.manage && c.may('can_lock')) ? 'locked' : null),
    edit: (q) => view ?? (c.edit(q) ? null : 'item'),
    remove: (q) => view ?? (c.remove(q) ? null : 'remove'),
  };
}
const RULE: Partial<Record<Why | 'locked', PartyRule>> = {
  item: 'can_control',
  remove: 'can_clear',
  insert: 'can_insert',
  skip: 'can_skip',
  reorder: 'can_reorder',
  clear: 'can_clear',
  lock: 'can_lock',
};
/** Why an action is unavailable, stating who it is currently open to. */
export const whyText = (w: Why | 'locked', room: Room | null) =>
  w === 'locked'
    ? t('queue.locked_guest')
    : t(`queue.reason.${w}`, {
        who: t(`settings.party.level.${levelOf(room, RULE[w] ?? 'can_control')}`),
      });

export const working = (j: ImportJob) =>
  j.state !== 'done' && j.state !== 'failed' && j.state !== 'cancelled';
/**
 * How many songs were actually added after sending a batch of requests (ones already playing count
 * too).
 */
export function countAdded(before: Set<string>, room: Room | null) {
  return [room?.current, ...(room?.queue ?? [])].filter((q) => q && !before.has(q.id)).length;
}
/** You are one of the singers. */
export const isMine = (q: Pick<QueueItem, 'singers'>, me: string | undefined) =>
  !!me && q.singers.some((s) => s.profile?.id === me);
