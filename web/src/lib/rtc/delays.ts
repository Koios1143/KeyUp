import type { Member, Room, RoomMode, SingerSlot } from '../api/types';

/**
 * Time alignment for online singing together. All pure functions; every time is in real
 * milliseconds (not song milliseconds).
 *
 * The backing track position each person hears = the room transport position at "now - delay".
 * Singer i sings to the backing track they hear, and the voice takes L(i→n) to reach the ears of n,
 * so n only has to set their own delay = d(i) + L(i→n) for the voice they hear to land on the beat.
 * When listening to several singers, take the maximum, and pad the voices that arrive earlier with
 * extra waiting.
 */
export const DEFAULT_LATENCY_MS = 120;
export const MAX_DELAY_MS = 1500;
export const MAX_PERFORMERS = 6;
/** When singing together, the most watchers each singer sends audio to. */
export const MAX_LISTENERS = 6;

export type Voice = {
  id: string;
  /** Whether to play */
  audible: boolean;
  /** How much longer to wait before playing */
  pad: number;
  /** How much later than the backing track it plays; 0 is aligned */
  late: number;
};
export type Plan = { delay: number; voices: Voice[] };
export type Heard = {
  id: string;
  /** The other side's own backing track delay */
  delay: number;
  /** From the other person singing to this user hearing it; null if unknown */
  latency: number | null;
};

export const isPerformer = (m: Member) =>
  m.connected && (m.kind === 'singer' || m.kind === 'stage');
const byOrder = (a: Member, b: Member) => a.order - b.order || (a.id < b.id ? -1 : 1);
/** People who can join the call, in order, at most six. */
export const performers = (room: Room) =>
  room.members.filter(isPerformer).sort(byOrder).slice(0, MAX_PERFORMERS);

/**
 * Everyone sings the same song at the same time: singers cannot hear each other, only watchers can
 * hear.
 */
export const isTogether = (room: Room | null | undefined) => room?.mode === 'together';
/**
 * When singing together, who sings and who listens to this song. Singers are not connected to each
 * other; listeners only receive and do not send.
 */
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
/**
 * Singing together and actually playing: microphone audio is sent only during this time, so nobody
 * hears you in the waiting room or on the result screen.
 */
export const onAir = (room: Room) => room.phase === 'singing';

/**
 * Which screen performs this slot in an online room. `member_id` is the device at the time of the
 * request, which may be a phone remote or a closed tab;
 * when it cannot perform, use an open stage of the same account instead. null if nobody can sing.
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
/**
 * In a relay singers all follow the original timing, the same as "split by line", however the room
 * normally sings.
 */
export const singingMode = (room: Room): RoomMode =>
  room.mode !== 'local' && room.current?.relay ? 'split' : room.mode;
/** Who sings this song, in part order. */
export function singersOf(room: Room): string[] {
  const all = performers(room),
    slots = room.current?.singers ?? [];
  if (!room.current || room.mode === 'local') return [];
  if (isTogether(room)) return sides(room).singers;
  if (singingMode(room) === 'chain') return all.filter((m) => m.mic).map((m) => m.id);
  const singing = new Set(slots.map((s) => performerFor(s, room)?.id));
  return all.filter((m) => singing.has(m.id)).map((m) => m.id);
}

/**
 * How much this client should delay, and how to play each call peer. Free conversation when
 * `playing=false`.
 */
export function planFor(
  mode: RoomMode,
  me: string,
  singers: string[],
  heard: Heard[],
  playing: boolean,
): Plan {
  // Singing together: singers hear only their own backing track; watchers wait for the slowest one
  // so every voice is aligned. Nobody can hear anything while not singing.
  if (mode === 'together' && (!playing || singers.includes(me)))
    return { delay: 0, voices: heard.map((h) => ({ id: h.id, audible: false, pad: 0, late: 0 })) };
  if (!playing || mode === 'local')
    return { delay: 0, voices: heard.map((h) => ({ id: h.id, audible: true, pad: 0, late: 0 })) };
  const mine = singers.indexOf(me),
    arrive = (h: Heard) => h.delay + (h.latency ?? DEFAULT_LATENCY_MS);
  // Split by line: singers all follow the original timing, so each other's voices arrive late;
  // those who only listen can still be fully aligned.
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

/**
 * Compute the delays for the whole room at once. `latency(i, n)` is from i singing to n hearing.
 * Used for estimates and tests; in actual operation each person computes only their own.
 */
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

export type Settle = {
  delay: number;
  /** When the target started staying low */
  lowSince: number | null;
};
const MARGIN = 10,
  SLACK = 40,
  HOLD_MS = 8000,
  STEP = 5;
/**
 * Avoid constantly nudging the backing track: increase immediately when it is not enough (with a
 * little margin), reduce only after 8 stable seconds when it is too much; jump straight to the
 * target when not singing.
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
/**
 * Fixed buffering of one Opus packet per 10 ms plus browser capture and WebAudio handoff.
 * Calibrated by loopback tests.
 */
export const PIPELINE_MS = 22;
/**
 * Estimated time from the other person singing to this user hearing it. Cannot be estimated without
 * RTT.
 */
export function oneWayMs(s: PathSample): number | null {
  if (s.rttMs === null) return null;
  return s.captureMs + PIPELINE_MS + s.rttMs / 2 + (s.jitterBufferMs ?? 40) + s.outputMs;
}
