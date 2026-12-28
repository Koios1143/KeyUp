import type { IceServer } from '../api/types';

/**
 * User-defined ICE servers, stored on this device. When the host has its own, the host's take
 * precedence (`managedIce`).
 */
export type IceSetting = { stun: string; turn: string; username: string; credential: string };
export const DEFAULT_STUN = 'stun:stun.cloudflare.com:3478';
export const DEFAULT_ICE: IceSetting = {
  stun: DEFAULT_STUN,
  turn: '',
  username: '',
  credential: '',
};
const KEY = 'kara_ice',
  OK = /^(stun|stuns|turn|turns):[^\s?]+(\?transport=(udp|tcp))?$/i;
export const splitUrls = (s: string) => s.split(/[\s,]+/).filter(Boolean);
export const validUrls = (s: string, kind: 'stun' | 'turn') =>
  splitUrls(s).every((u) => OK.test(u) && u.toLowerCase().startsWith(kind));
export function loadIce(): IceSetting {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (s && typeof s === 'object') return { ...DEFAULT_ICE, ...s };
  } catch {
    /* Use the default */
  }
  return { ...DEFAULT_ICE };
}
export function saveIce(s: IceSetting) {
  try {
    localStorage.setItem(KEY, JSON.stringify(s));
  } catch {
    /* Private browsing */
  }
}
export function toServers(s: IceSetting): RTCIceServer[] {
  const stun = splitUrls(s.stun).filter((u) => validUrls(u, 'stun')),
    turn = splitUrls(s.turn).filter((u) => validUrls(u, 'turn')),
    out: RTCIceServer[] = [];
  if (stun.length) out.push({ urls: stun });
  if (turn.length) out.push({ urls: turn, username: s.username, credential: s.credential });
  return out;
}
/** The browser throws an error on a TURN server without a username and password, so skip those. */
const adapt = (list: IceServer[] | null | undefined): RTCIceServer[] =>
  (list ?? [])
    .filter((s) => s.urls.length && (s.credential || s.urls.every((u) => !/^turns?:/i.test(u))))
    .map((s) => ({
      urls: s.urls,
      ...(s.username ? { username: s.username } : {}),
      ...(s.credential ? { credential: s.credential } : {}),
    }));
/**
 * Servers set centrally by the host: first those given on joining a room (including TURN
 * credentials for signed-in people), then those in the public info.
 */
export function managedIce(
  welcome?: IceServer[] | null,
  info?: { ice_servers?: IceServer[] } | null,
): RTCIceServer[] {
  const w = adapt(welcome);
  return w.length ? w : adapt(info?.ice_servers);
}
/**
 * A phone microphone on the local network needs no external server. This device's settings are used
 * only when the host has none.
 */
export function iceServers(
  online: boolean,
  welcome?: IceServer[] | null,
  info?: { ice_servers?: IceServer[] } | null,
): RTCIceServer[] {
  if (!online) return [];
  const given = managedIce(welcome, info);
  return given.length ? given : toServers(loadIce());
}
