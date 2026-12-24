import type { HistoryItem, ImportJob, MicConfig, Part, Profile, QueueItem, Room, SingerSlot, Song } from '@/lib/api/types';
import { t } from '@/lib/i18n';
import { levelOf, permissions, type PartyRule } from '@/pages/remote/permissions';

/** 兩首歌之間：倒數（派對規則的 start_countdown_s）加上成績畫面（show_result_ms）。 */
const READY_MS = 4000, RESULT_MS = 12000;

/** 這首歌實際會播多久，已計入速度。 */
export function playMs(q: Pick<QueueItem, 'song' | 'rate'>) { return q.song.duration_ms / (q.rate || 1); }
export type Plan = { starts: Record<string, number>; end: number; total: number };
/** 每首預計開始的時間。`left` 是目前這首剩下的毫秒數，沒有在播就是 0。 */
export function schedule(queue: QueueItem[], now: number, left: number, resultMs = RESULT_MS, readyMs = READY_MS): Plan {
  let t = now + left, busy = left > 0, total = 0; const starts: Record<string, number> = {};
  for (const q of queue) { t += (busy ? resultMs : 0) + readyMs; starts[q.id] = t; const ms = playMs(q); t += ms; total += ms; busy = true; }
  return { starts, end: t, total };
}
/** 目前這首剩下多久。成績畫面視為已結束。 */
export function leftMs(room: Room | null, position: number) {
  const c = room?.current; if (!c || room.phase === 'result' || room.phase === 'idle') return 0;
  return Math.max(0, c.song.duration_ms - position) / (c.rate || 1);
}
export const singerNames = (q: QueueItem) => q.singers.map((s) => s.profile?.name).filter(Boolean).join(t('common.sep.and')) || q.requested_by?.name || '';

const PARTS: Part[] = ['a', 'b', 'c', 'd'];
/** 加入或移除一位演唱者；至少保留一位，最多四位。沒有變化時回傳 null。 */
export function toggleSinger(list: SingerSlot[], p: Profile, member: string | null): SingerSlot[] | null {
  const now = list.filter((s) => s.profile), has = now.some((s) => s.profile?.id === p.id);
  // 移除後往前遞補，否則會空著 A 部沒有人唱。
  if (has) {
    const left = now.filter((s) => s.profile?.id !== p.id), order = left.map((s) => s.part).sort();
    return left.length ? left.map((s) => ({ ...s, part: PARTS[order.indexOf(s.part)] })) : null;
  }
  if (now.length >= PARTS.length) return null;
  return [...now, { part: PARTS.find((x) => !now.some((s) => s.part === x)) ?? 'a', profile: p, mic_id: sharesMic(now) ? now[0].mic_id : null, member_id: member }];
}
/** 第 `at` 位換成另一個人，分部與麥克風不變；`at` 等於人數時是加一個人。對方已經在唱就兩人對調。沒有變化時回傳 null。 */
export function putSinger(list: SingerSlot[], at: number, p: Profile, member: string | null, mics: MicConfig[]): SingerSlot[] | null {
  const now = list.filter((s) => s.profile), from = now.findIndex((s) => s.profile?.id === p.id);
  if (from === at || (at >= now.length && (from >= 0 || now.length >= PARTS.length))) return null;
  if (at >= now.length) return toggleSinger(now, p, member);
  const phone = (id?: string | null) => mics.some((m) => m.id === id && m.device_id === 'external');
  if (from >= 0 && (phone(now[at].mic_id) || phone(now[from].mic_id))) return now.map((s, i) => (i === at ? { ...s, profile: p, member_id: member, mic_id: null } : i === from ? { ...s, profile: now[at].profile, member_id: now[at].member_id, mic_id: null } : s));
  if (from >= 0) return now.map((s, i) => (i === at ? { ...s, profile: p, member_id: member } : i === from ? { ...s, profile: now[at].profile, member_id: now[at].member_id } : s));
  // 手機只屬於本人；換上來的人自己有麥克風時用他的，由伺服器分配
  const keep = sharesMic(now) || (!phone(now[at].mic_id) && !mics.some((m) => m.enabled && m.profile_id === p.id));
  return now.map((s, i) => (i === at ? { ...s, profile: p, member_id: member, mic_id: keep ? s.mic_id : null } : s));
}
/** 兩個人各拿一支時對調麥克風。手機是本人的，不能對調。 */
export function swapMics(l: SingerSlot[], mics: MicConfig[]): SingerSlot[] | null {
  const [a, b] = l; if (l.length !== 2 || !a.mic_id || !b.mic_id || a.mic_id === b.mic_id || l.some((s) => mics.find((m) => m.id === s.mic_id)?.device_id === 'external')) return null;
  return [{ ...a, mic_id: b.mic_id }, { ...b, mic_id: a.mic_id }];
}
/** 兩位以上的演唱者指定同一支麥克風：只收一份歌聲，所有人得到同一個分數。條件與舞台相同。 */
export const sharesMic = (l: SingerSlot[]) => l.length > 1 && !!l[0].mic_id && l.every((s) => s.mic_id === l[0].mic_id);
/** 開啟時全部用同一支：先用已經指定的，再用綁定給其中一人的，最後用第一支。關閉時只留第一位的，其他人由伺服器重新分配。沒有麥克風時回傳 null。 */
export function shareMic(l: SingerSlot[], on: boolean, mics: MicConfig[]): SingerSlot[] | null {
  if (!on) return l.map((s, i) => (i ? { ...s, mic_id: null } : s));
  const list = mics.filter((m) => m.enabled), one = list.find((m) => l.some((s) => s.mic_id === m.id)) ?? list.find((m) => m.profile_id && l.some((s) => s.profile?.id === m.profile_id)) ?? list[0];
  return one ? l.map((s) => ({ ...s, mic_id: one.id })) : null;
}
/** 再次點歌：同一個人沿用上次的 Key，換人就重新建議。 */
export const againKey = (h: HistoryItem, me: string | undefined) => (me && h.item.singers.length === 1 && h.item.singers[0].profile?.id === me ? h.item.key : null);

export const canScore = (s: Song) => s.mode !== 'simple' && s.readiness.melody;

export type Why = 'viewer' | 'offline' | 'item' | 'remove' | 'insert' | 'skip' | 'reorder' | 'clear' | 'lock' | 'save';
export type QueueCan = {
  /** 只能看，或沒有連線 */ view: Why | null;
  /** 排序與洗牌 */ reorder: Why | null;
  clear: Why | null; lock: Why | null; insert: Why | null; playNow: Why | null; save: Why | null;
  /** 點歌；'locked' 為暫停點歌中 */ add: Why | 'locked' | null;
  edit: (q: QueueItem) => Why | null; remove: (q: QueueItem) => Why | null;
};
/** 與 kara-server rooms/state.rs 相同的規則。null 代表可以，否則為原因。 */
export function queueCan(room: Room | null, me: string | null, online: boolean): QueueCan {
  const c = permissions(room, me), self = room?.members.find((m) => m.id === me), view: Why | null = !online || !room || !self ? 'offline' : self.kind === 'viewer' ? 'viewer' : null;
  const role = self?.profile?.role, need = (rule: PartyRule, why: Why) => view ?? (c.may(rule) ? null : why), insert = need('can_insert', 'insert');
  return {
    view, reorder: need('can_reorder', 'reorder'), clear: need('can_clear', 'clear'), lock: need('can_lock', 'lock'),
    // 會切掉正在唱的歌或成績畫面時，還要能切歌。
    insert, playNow: insert ?? (room?.phase !== 'idle' && !c.disrupt ? 'skip' : null),
    save: view ?? (role && role !== 'guest' ? null : 'save'),
    // 暫停時訪客一律要等，即使規則開放所有人暫停點歌。
    add: view ?? (room?.queue_locked && !(c.manage && c.may('can_lock')) ? 'locked' : null),
    edit: (q) => view ?? (c.edit(q) ? null : 'item'), remove: (q) => view ?? (c.remove(q) ? null : 'remove'),
  };
}
const RULE: Partial<Record<Why | 'locked', PartyRule>> = { item: 'can_control', remove: 'can_clear', insert: 'can_insert', skip: 'can_skip', reorder: 'can_reorder', clear: 'can_clear', lock: 'can_lock' };
/** 不能操作的原因，寫出目前開放給誰。 */
export const whyText = (w: Why | 'locked', room: Room | null) => (w === 'locked' ? t('queue.locked_guest') : t(`queue.reason.${w}`, { who: t(`settings.party.level.${levelOf(room, RULE[w] ?? 'can_control')}`) }));

export const working = (j: ImportJob) => j.state !== 'done' && j.state !== 'failed' && j.state !== 'cancelled';
/** 送出一批點歌後，實際多了幾首（已經開始播的也算）。 */
export function countAdded(before: Set<string>, room: Room | null) { return [room?.current, ...(room?.queue ?? [])].filter((q) => q && !before.has(q.id)).length; }
/** 自己是演唱者之一。 */
export const isMine = (q: Pick<QueueItem, 'singers'>, me: string | undefined) => !!me && q.singers.some((s) => s.profile?.id === me);
