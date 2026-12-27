import type { Member, Room, RoomMode, SingerSlot } from '../api/types';

/**
 * 線上合唱的時間對齊。全部是純函式，時間單位一律是真實毫秒（不是歌曲毫秒）。
 *
 * 每個人聽到的伴奏位置 = 房間 transport 在「現在 − delay」時的位置。
 * 歌手 i 照自己聽到的伴奏唱，歌聲經過 L(i→n) 才到 n 的耳朵，
 * 所以 n 只要讓自己的 delay = d(i) + L(i→n)，聽到的歌聲就剛好對拍。
 * 同時聽多位歌手時取最大值，較早到的歌聲再補等待時間（pad）。
 */
export const DEFAULT_LATENCY_MS = 120;
export const MAX_DELAY_MS = 1500;
export const MAX_PERFORMERS = 6;
/** 一起唱時，每位演唱者最多把聲音送給幾位旁觀的人。 */
export const MAX_LISTENERS = 6;

export type Voice = {
  id: string;
  /** 是否播放 */ audible: boolean;
  /** 播放前要再等多久 */ pad: number;
  /** 播放時比伴奏晚多少，0 為對齊 */ late: number;
};
export type Plan = { delay: number; voices: Voice[] };
export type Heard = {
  id: string;
  /** 對方自己的伴奏延遲 */ delay: number;
  /** 對方開口到我聽見；未知為 null */ latency: number | null;
};

export const isPerformer = (m: Member) =>
  m.connected && (m.kind === 'singer' || m.kind === 'stage');
const byOrder = (a: Member, b: Member) => a.order - b.order || (a.id < b.id ? -1 : 1);
/** 能加入通話的人，依順序，最多六位。 */
export const performers = (room: Room) =>
  room.members.filter(isPerformer).sort(byOrder).slice(0, MAX_PERFORMERS);

/** 每個人同時唱同一首歌：唱的人聽不到彼此，只有旁觀的人聽得到。 */
export const isTogether = (room: Room | null | undefined) => room?.mode === 'together';
/** 一起唱時，這首歌由誰唱、誰在聽。唱的人之間不連線；聽的人只收，不送。 */
export function sides(room: Room): { singers: string[]; listeners: string[] } {
  const all = room.members.filter(isPerformer).sort(byOrder),
    slots = new Set(room.current?.singers.map((s) => s.member_id) ?? []);
  return {
    singers: all.filter((m) => slots.has(m.id)).map((m) => m.id),
    listeners: room.current
      ? all
          .filter((m) => !slots.has(m.id))
          .slice(0, MAX_LISTENERS)
          .map((m) => m.id)
      : [],
  };
}
/** 一起唱、而且真的在播放：麥克風的聲音只在這時候送出去，等待室與成績畫面不會有人聽到你。 */
export const onAir = (room: Room) => room.phase === 'singing';

/**
 * 線上房間裡這個名額由哪個畫面演唱。`member_id` 是點歌時的裝置，可能是手機遙控或已經關掉的分頁，
 * 不能演唱時改用同一個帳號開著的舞台。沒有人能唱就是 null。
 */
export function performerFor(
  slot: Pick<SingerSlot, 'member_id' | 'profile'>,
  room: Room,
): Member | null {
  const all = performers(room),
    exact = slot.member_id ? all.find((m) => m.id === slot.member_id) : undefined;
  if (exact) return exact;
  const who = slot.profile?.id ?? room.members.find((m) => m.id === slot.member_id)?.profile?.id,
    mine = who ? all.filter((m) => m.profile?.id === who) : [];
  return mine.find((m) => m.mic) ?? mine[0] ?? null;
}
/** 接力時歌手都照原時間唱，和「一人一句」相同，不論房間平常怎麼唱。 */
export const singingMode = (room: Room): RoomMode =>
  room.mode !== 'local' && room.current?.relay ? 'split' : room.mode;
/** 這首歌由誰唱，依合唱順序。 */
export function singersOf(room: Room): string[] {
  const all = performers(room),
    slots = room.current?.singers ?? [];
  if (!room.current || room.mode === 'local') return [];
  if (isTogether(room)) return sides(room).singers;
  if (singingMode(room) === 'chain') return all.filter((m) => m.mic).map((m) => m.id);
  const singing = new Set(slots.map((s) => performerFor(s, room)?.id));
  return all.filter((m) => singing.has(m.id)).map((m) => m.id);
}

/** 我該延遲多少，以及每位通話對象要怎麼播放。`playing=false` 時自由交談。 */
export function planFor(
  mode: RoomMode,
  me: string,
  singers: string[],
  heard: Heard[],
  playing: boolean,
): Plan {
  // 一起唱：唱的人只聽自己的伴奏；旁觀的人等最慢的那一位，每個人的歌聲都對齊。沒在唱時誰也聽不到。
  if (mode === 'together' && (!playing || singers.includes(me)))
    return { delay: 0, voices: heard.map((h) => ({ id: h.id, audible: false, pad: 0, late: 0 })) };
  if (!playing || mode === 'local')
    return { delay: 0, voices: heard.map((h) => ({ id: h.id, audible: true, pad: 0, late: 0 })) };
  const mine = singers.indexOf(me),
    arrive = (h: Heard) => h.delay + (h.latency ?? DEFAULT_LATENCY_MS);
  // 一人一句：歌手都照原時間唱，彼此的歌聲會晚到；只聽的人仍可完全對齊。
  if (mode === 'split' && mine >= 0)
    return {
      delay: 0,
      voices: heard.map((h) => ({
        id: h.id,
        audible: singers.includes(h.id),
        pad: 0,
        late: Math.round(arrive(h)),
      })),
    };
  const before = new Set(mine < 0 ? singers : singers.slice(0, mine)),
    sources = heard.filter((h) => before.has(h.id));
  const delay = Math.min(
    MAX_DELAY_MS,
    sources.reduce((d, h) => Math.max(d, arrive(h)), 0),
  );
  return {
    delay,
    voices: heard.map((h) =>
      before.has(h.id)
        ? {
            id: h.id,
            audible: true,
            pad: Math.max(0, delay - arrive(h)),
            late: Math.max(0, arrive(h) - delay),
          }
        : { id: h.id, audible: false, pad: 0, late: 0 },
    ),
  };
}

/** 一次算出整個房間的延遲。`latency(i, n)` 為 i 開口到 n 聽見。用於預估與測試；實際執行時每個人只算自己的。 */
export function planRoom(
  mode: RoomMode,
  everyone: string[],
  singers: string[],
  latency: (from: string, to: string) => number | null,
): Map<string, Plan> {
  const out = new Map<string, Plan>(),
    order = [...singers, ...everyone.filter((x) => !singers.includes(x))];
  for (const me of order)
    out.set(
      me,
      planFor(
        mode,
        me,
        singers,
        order
          .filter((x) => x !== me)
          .map((id) => ({ id, delay: out.get(id)?.delay ?? 0, latency: latency(id, me) })),
        true,
      ),
    );
  return out;
}

export type Settle = { delay: number; /** 目標持續偏低的起始時間 */ lowSince: number | null };
const MARGIN = 10,
  SLACK = 40,
  HOLD_MS = 8000,
  STEP = 5;
/**
 * 避免一直微調伴奏：不夠時立刻加（多留一點餘裕），太多時等穩定 8 秒才減；沒在唱時直接到位。
 */
export function settle(prev: Settle, target: number, now: number, playing: boolean): Settle {
  const up = target <= 0 ? 0 : Math.min(MAX_DELAY_MS, Math.ceil((target + MARGIN) / STEP) * STEP);
  if (!playing || target > prev.delay || prev.delay === 0) return { delay: up, lowSince: null };
  if (prev.delay - up < SLACK && target > 0) return { delay: prev.delay, lowSince: null };
  if (target <= 0) return { delay: 0, lowSince: null };
  const since = prev.lowSince ?? now;
  return now - since >= HOLD_MS
    ? { delay: up, lowSince: null }
    : { delay: prev.delay, lowSince: since };
}

export type PathSample = {
  rttMs: number | null;
  jitterBufferMs: number | null;
  captureMs: number;
  outputMs: number;
};
/** Opus 10 ms 一包，加上瀏覽器收音與 WebAudio 銜接的固定緩衝。由 loopback 測試校正。 */
export const PIPELINE_MS = 22;
/** 對方開口到我聽見的估計時間。沒有 RTT 就無法估計。 */
export function oneWayMs(s: PathSample): number | null {
  if (s.rttMs === null) return null;
  return s.captureMs + PIPELINE_MS + s.rttMs / 2 + (s.jitterBufferMs ?? 40) + s.outputMs;
}
