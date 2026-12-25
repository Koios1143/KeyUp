import type { Chart, Part, QueueItem, Room } from '@/lib/api/types';
import { performerFor, performers } from '@/lib/rtc/delays';
import type { Singer } from './engine/types';

const ORDER = ['a', 'b', 'c', 'd'] as const satisfies readonly Part[];
export type Cast = Singer & { micId?: string | null };

/** 一人一句，且歌曲本身沒有分部時，要把句子分給幾個人。 */
export const splits = (item: QueueItem, room: Room, n: number) => room.mode === 'split' && item.song.parts < 2 && n > 1;
/** 依歌曲、房間模式與指定的演唱者決定每個人的顏色（part）與要唱的句子（scorePart）。 */
export function assignParts(item: QueueItem, room: Room): Cast[] {
  let slots = item.singers.slice(0, 4).map((s) => ({ part: s.part, profile: s.profile ?? null, memberId: s.member_id ?? null, micId: s.mic_id ?? null }));
  if (room.mode !== 'local' && (room.mode === 'chain' || !slots.length) && room.mode !== 'turns') slots = performers(room).filter((m) => m.mic).slice(0, 4).map((m, i) => ({ part: slots.find((s) => s.memberId === m.id)?.part ?? ORDER[i], profile: m.profile ?? null, memberId: m.id, micId: null }));
  if (!slots.length) slots = [{ part: 'a', profile: item.requested_by ?? null, memberId: null, micId: null }];
  if (room.mode !== 'local') slots = slots.map((s) => ({ ...s, memberId: performerFor({ profile: s.profile, member_id: s.memberId }, room)?.id ?? s.memberId }));
  const used = new Set<Part>(), split = splits(item, room, slots.length), duet = item.song.parts > 1 && slots.length > 1;
  return slots.map((s) => { const own = ORDER.find((p) => p === s.part && !used.has(p)) ?? ORDER.find((p) => !used.has(p)) ?? 'd'; used.add(own); return { part: own, scorePart: split ? own : duet ? s.part : 'all', profile: s.profile, source: 'none' as const, memberId: s.memberId, micId: s.micId }; });
}
export type MicSlot = { index: number; id: string | null; profileId: string | null; memberId?: string };
/** 決定誰用哪支麥克風。手機麥克風優先給本人，其次是指定的麥克風，最後依序分配。 */
export function giveMics(cast: Cast[], opts: { online: boolean; me: string | null; mics: MicSlot[]; phones: MicSlot[] }): Singer[] {
  const { online, me, mics, phones } = opts, free = new Set([...phones, ...mics]), got = new Map<Cast, MicSlot>(), take = (s: Cast, m?: MicSlot) => { if (m && free.has(m) && !got.has(s)) { free.delete(m); got.set(s, m); } }, clean = ({ micId: _, ...s }: Cast): Singer => s;
  // 線上房間只唱自己的部分。接進來的手機一定是同一個帳號的（`micTarget`），拿著手機就是要用它唱。
  if (online) { const own = phones[0] ?? mics[0]; return cast.map((s) => clean(s.memberId === me ? (own ? { ...s, source: 'local', mic: own.index } : { ...s, source: 'none' }) : { ...s, source: 'remote' })); }
  for (const s of cast) take(s, phones.find((p) => (s.memberId && p.memberId === s.memberId) || (s.profile && p.profileId === s.profile.id)));
  for (const s of cast) take(s, mics.find((m) => s.micId && m.id === s.micId)); for (const s of cast) take(s, mics.find((m) => s.profile && m.profileId === s.profile.id)); for (const s of cast) take(s, [...free].find((m) => !m.profileId || !cast.some((c) => c.profile?.id === m.profileId)));
  return cast.map((s) => { let m = got.get(s); // 只有一支麥克風的合唱：輪流拿著唱，各自只算自己的句子
    if (!m && s.scorePart !== 'all') m = [...got].find(([o]) => o.scorePart !== 'all' && o.scorePart !== s.scorePart)?.[1]; return clean(m ? { ...s, source: 'local', mic: m.index } : s); });
}
/** 一支麥克風聽得到所有人：分不出是誰，所以每個人都用同一支，唱全部的句子，得到同一個分數。 */
export function shareMic(cast: Cast[], opts: { mics: MicSlot[]; phones: MicSlot[] }): Singer[] {
  const all = [...opts.phones, ...opts.mics], m = all.find((x) => x.id && cast.some((s) => s.micId === x.id)) ?? all[0];
  return cast.map(({ micId: _, ...s }) => ({ ...s, scorePart: 'all', ...(m ? { source: 'local' as const, mic: m.index } : {}) }));
}
/** 把獨唱的譜面依句輪流分給 n 個人。每個用戶端算出的結果都一樣。 */
export function splitChart(c: Chart, n: number): Chart {
  let k = -1; const who = c.lines.map((l) => (l.background ? null : ORDER[++k % n])), part = (i: number): Part => who[i] ?? who.slice(0, i).reverse().find((x) => x) ?? 'a';
  return { ...c, lines: c.lines.map((l, i) => ({ ...l, part: part(i) })), notes: c.notes.map((x) => { const i = x.line ?? c.lines.findIndex((l) => !l.background && x.start_ms < l.end_ms); return i < 0 ? x : { ...x, part: part(i) }; }) };
}
