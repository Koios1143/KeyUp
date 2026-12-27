import type { LiveScore, Part, PitchFrame } from '../api/types';

/**
 * Content relayed through the server `signal`. `s` is the id of the sender's current connection and
 * `r` is the recipient id the sender knows, used to tell apart stale messages from before a reload.
 */
export type Signal = { s: string; r: string | null } & (
  | { t: 'hi' }
  | { t: 'bye' }
  | { t: 'sdp'; d: { type: RTCSdpType; sdp: string } }
  | { t: 'ice'; c: RTCIceCandidateInit[] }
);
/**
 * The room host asks the other side to turn on their microphone. It can only ask; muting and order
 * go through `set_member`, which the server carries out.
 */
export type Ask = { t: 'ask'; do: 'unmute' };
const isStr = (x: unknown, max = 80): x is string => typeof x === 'string' && x.length <= max;
const finite = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x);
const TYPES = ['offer', 'answer', 'pranswer', 'rollback'];

/** Parse and validate. Data from the other side is untrusted, so drop anything invalid. */
export function parseSignal(data: string): Signal | Ask | null {
  let m: Record<string, unknown>;
  try {
    m = JSON.parse(data);
  } catch {
    return null;
  }
  if (!m || typeof m !== 'object') return null;
  if (m.t === 'ask') return m.do === 'unmute' ? { t: 'ask', do: 'unmute' } : null;
  if (!isStr(m.s) || !(m.r === null || isStr(m.r))) return null;
  const head = { s: m.s, r: m.r as string | null };
  if (m.t === 'hi' || m.t === 'bye') return { ...head, t: m.t };
  if (m.t === 'sdp') {
    const d = m.d as { type?: unknown; sdp?: unknown } | null;
    return d && TYPES.includes(d.type as string) && isStr(d.sdp ?? '', 60_000)
      ? { ...head, t: 'sdp', d: { type: d.type as RTCSdpType, sdp: (d.sdp as string) ?? '' } }
      : null;
  }
  if (m.t === 'ice' && Array.isArray(m.c) && m.c.length <= 64)
    return {
      ...head,
      t: 'ice',
      c: m.c.filter(
        (c) => c && typeof c === 'object' && isStr((c as RTCIceCandidateInit).candidate, 1000),
      ),
    };
  return null;
}

/** Data channel content. Field names are short because it is sent many times a second. */
export type PeerData =
  /**
   * Own state: backing track delay d, capture latency c, muted m, server time t used for clock sync
   * and the song position p heard at that time
   */
  | { k: 'st'; d: number; c: number; m: boolean; t: number; p: number | null }
  /** This side's measurement of "from the peer singing to it being heard here" */
  | { k: 'lat'; ms: number }
  | { k: 'p'; part: Part; f: PitchFrame[] }
  | { k: 's'; score: LiveScore };
const PARTS = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'all'];
export function packPitch(part: Part, frames: PitchFrame[]) {
  const r = (x: number) => Math.round(x * 100) / 100;
  return JSON.stringify({
    k: 'p',
    part,
    f: frames.map((f) => [
      Math.round(f.t_ms),
      f.midi == null ? null : r(f.midi),
      r(f.confidence),
      Math.round(f.rms_db),
    ]),
  });
}
export function parseData(data: unknown): PeerData | null {
  if (typeof data !== 'string' || data.length > 20_000) return null;
  let m: Record<string, unknown>;
  try {
    m = JSON.parse(data);
  } catch {
    return null;
  }
  if (!m || typeof m !== 'object') return null;
  if (m.k === 'st')
    return finite(m.d) &&
      finite(m.c) &&
      finite(m.t) &&
      m.d >= 0 &&
      m.d <= 5000 &&
      m.c >= 0 &&
      m.c <= 1000
      ? { k: 'st', d: m.d, c: m.c, m: !!m.m, t: m.t, p: finite(m.p) ? m.p : null }
      : null;
  if (m.k === 'lat')
    return finite(m.ms) && m.ms >= 0 && m.ms <= 5000 ? { k: 'lat', ms: m.ms } : null;
  if (m.k === 'p' && PARTS.includes(m.part as string) && Array.isArray(m.f)) {
    const f = m.f
      .slice(0, 100)
      .filter(
        (x): x is number[] =>
          Array.isArray(x) &&
          finite(x[0]) &&
          (x[1] === null || (finite(x[1]) && x[1] >= 0 && x[1] <= 127)) &&
          finite(x[2]) &&
          finite(x[3]),
      )
      .map((x) => ({ t_ms: x[0], midi: x[1], confidence: x[2], rms_db: x[3] }));
    return f.length ? { k: 'p', part: m.part as Part, f } : null;
  }
  if (m.k === 's') {
    const s = m.score as LiveScore | null;
    return s && PARTS.includes(s.part) && finite(s.total) && finite(s.combo)
      ? {
          k: 's',
          score: {
            ...s,
            total: Math.min(100, Math.max(0, s.total)),
            techniques: Array.isArray(s.techniques) ? s.techniques.slice(0, 64) : [],
          },
        }
      : null;
  }
  return null;
}
