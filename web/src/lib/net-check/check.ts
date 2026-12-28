import { api, ApiFail, BASE } from '@/lib/api';
import { iceServers } from '@/lib/rtc/ice';
import { session } from '@/lib/state/session.svelte';

/** The order of the checks. */
export type Step = 'reach' | 'latency' | 'secure' | 'socket' | 'room' | 'speed' | 'voice';
export type Problem =
  | 'no_internet'
  | 'unreachable'
  | 'expired'
  | 'no_https'
  | 'ws_blocked'
  | 'room_gone'
  | 'wait'
  | 'slow'
  | 'far'
  | 'no_public';
/**
 * One result. No `problem` means fine; `value` is in milliseconds or Mbps. `stops` means you cannot
 * get in until it is solved.
 */
export type Finding = { step: Step; problem?: Problem; stops?: boolean; value?: number };

/** Songs are 24-bit FLAC; the median total of the three tracks is about 4 Mbps. */
export const SONG_MBPS = 4;
const FAR_MS = 250,
  SPEED_MS = 1500,
  QUICK = '.trycloudflare.com';
export type CheckOptions = {
  /** The room code to join; the room is not checked when omitted */
  code?: string;
  signal?: AbortSignal;
  /** Called as each item completes */
  onfinding?: (f: Finding) => void;
  onstep?: (s: Step) => void;
};

export const median = (v: number[]) => {
  const s = [...v].sort((a, b) => a - b),
    m = s.length >> 1;
  return s.length ? (s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2) : 0;
};
/**
 * Timed from the first chunk received. The connection is still ramping up during the first third,
 * which is ignored when there is enough data.
 */
export function mbps(chunks: { at: number; bytes: number }[]): number {
  if (chunks.length < 2) return 0;
  const first = chunks[0].at,
    last = chunks[chunks.length - 1].at,
    skip = first + (last - first) / 3,
    used = chunks.findIndex((c) => c.at >= skip),
    from = chunks.length - used > 4 ? used : 0;
  const ms = last - chunks[from].at;
  return ms > 0 ? (chunks.slice(from + 1).reduce((n, c) => n + c.bytes, 0) * 8) / 1000 / ms : 0;
}
/** The most likely reason when it cannot be reached. */
export const whyDown = (host: string, online: boolean): Problem =>
  !online ? 'no_internet' : host.endsWith(QUICK) ? 'expired' : 'unreachable';

const within = (signal: AbortSignal | undefined, ms: number) =>
  signal ? AbortSignal.any([signal, AbortSignal.timeout(ms)]) : AbortSignal.timeout(ms);
async function ping(signal?: AbortSignal): Promise<number> {
  const n = Math.random().toString(36).slice(2),
    at = performance.now(),
    r = await fetch(`${BASE}/ping?n=${n}`, { cache: 'no-store', signal: within(signal, 6000) });
  const ms = performance.now() - at;
  if (!r.ok || typeof (await r.json()).proof !== 'string') throw new Error('not this server');
  return ms;
}
async function speed(signal?: AbortSignal): Promise<number | null> {
  const stop = new AbortController(),
    got: { at: number; bytes: number }[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const r = await fetch(`${BASE}/speed`, {
      cache: 'no-store',
      signal: AbortSignal.any([stop.signal, within(signal, 8000)]),
    });
    if (!r.ok || !r.body) return null;
    const read = r.body.getReader();
    timer = setTimeout(() => stop.abort(), SPEED_MS);
    for (;;) {
      const { done, value } = await read.read();
      if (done) break;
      got.push({ at: performance.now(), bytes: value.length });
    }
  } catch {
    if (signal?.aborted) throw signal.reason;
  } finally {
    clearTimeout(timer);
    stop.abort();
  }
  // Being too slow to finish even one chunk is also an answer.
  return mbps(got);
}
const socket = (signal?: AbortSignal) =>
  new Promise<boolean>((done) => {
    const url = new URL(`${BASE}/ws`, location.href);
    url.protocol = url.protocol.replace('http', 'ws');
    let s: WebSocket | undefined;
    const end = (ok: boolean) => {
        clearTimeout(id);
        s?.close();
        done(ok);
      },
      id = setTimeout(() => end(false), 6000);
    signal?.addEventListener('abort', () => end(false), { once: true });
    try {
      s = new WebSocket(url);
      s.onopen = () => end(true);
      s.onerror = () => end(false);
    } catch {
      end(false);
    }
  });
/**
 * Ask STUN whether it can see the public address. Without a configured STUN server there is no way
 * to know, so return null.
 */
async function publicAddress(signal?: AbortSignal): Promise<boolean | null> {
  const servers = iceServers(true, null, session.info);
  if (!servers.length || typeof RTCPeerConnection === 'undefined') return null;
  let pc: RTCPeerConnection;
  try {
    pc = new RTCPeerConnection({ iceServers: servers });
  } catch {
    return null;
  }
  try {
    return await new Promise<boolean>((done) => {
      const id = setTimeout(() => done(false), 5000);
      signal?.addEventListener(
        'abort',
        () => {
          clearTimeout(id);
          done(false);
        },
        { once: true },
      );
      pc.onicecandidate = (e) => {
        if (e.candidate ? /typ (srflx|relay)/.test(e.candidate.candidate) : true) {
          clearTimeout(id);
          done(!!e.candidate);
        }
      };
      pc.createDataChannel('check');
      pc.createOffer()
        .then((o) => pc.setLocalDescription(o))
        .catch(() => {
          clearTimeout(id);
          done(false);
        });
    });
  } finally {
    pc.close();
  }
}

/**
 * Run the checks in order and return all results. If the host cannot be reached, only the first
 * item is returned.
 */
export async function checkConnection(o: CheckOptions = {}): Promise<Finding[]> {
  const out: Finding[] = [],
    add = (f: Finding) => {
      if (o.signal?.aborted) return;
      out.push(f);
      o.onfinding?.(f);
    },
    step = (s: Step) => {
      o.signal?.throwIfAborted();
      o.onstep?.(s);
    };
  step('reach');
  const times: number[] = [];
  // The first one includes connection setup time and is not counted in latency.
  try {
    await ping(o.signal);
  } catch {
    o.signal?.throwIfAborted();
    add({ step: 'reach', problem: whyDown(location.hostname, navigator.onLine), stops: true });
    return out;
  }
  add({ step: 'reach' });
  step('latency');
  for (let i = 0; i < 5; i++)
    try {
      times.push(await ping(o.signal));
    } catch {
      o.signal?.throwIfAborted();
    }
  if (times.length) {
    const v = Math.max(1, Math.round(median(times)));
    add(v > FAR_MS ? { step: 'latency', problem: 'far', value: v } : { step: 'latency', value: v });
  }
  step('secure');
  add(
    isSecureContext && !!navigator.mediaDevices
      ? { step: 'secure' }
      : { step: 'secure', problem: 'no_https' },
  );
  step('socket');
  add(
    (await socket(o.signal))
      ? { step: 'socket' }
      : { step: 'socket', problem: 'ws_blocked', stops: true },
  );
  if (o.code) {
    step('room');
    // People who are not signed in cannot see the room's contents, but can ask whether this room
    // code accepts guests.
    try {
      await (session.me ? api.room(o.code) : api.nextGuest(o.code));
      add({ step: 'room' });
    } catch (e) {
      const c = e instanceof ApiFail ? e.code : 'internal';
      if (['not_found', 'room_code_required', 'invalid_input', 'room_closed'].includes(c))
        add({ step: 'room', problem: 'room_gone', stops: true });
      else if (c === 'rate_limited') add({ step: 'room', problem: 'wait', stops: true });
    }
  }
  step('speed');
  const v = await speed(o.signal);
  if (v !== null) {
    const n = v < 10 ? Math.round(v * 10) / 10 : Math.round(v);
    add(v < SONG_MBPS ? { step: 'speed', problem: 'slow', value: n } : { step: 'speed', value: n });
  }
  step('voice');
  const p = await publicAddress(o.signal);
  if (p !== null) add(p ? { step: 'voice' } : { step: 'voice', problem: 'no_public' });
  return out;
}
