import type { Profile, Room, ServerInfo } from '@/lib/api/types';
import { isOnline } from '@/lib/rtc/topology';

const LOOPBACK = /^(localhost|127\.|\[?::1\]?$|0\.0\.0\.0)/;
export const isLoopback = (host: string) => LOOPBACK.test(host) || host.endsWith('.localhost');
const HOME =
  /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|169\.254\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|\[?(f[cd][\da-f]{2}|fe[89ab][\da-f]):)/i;
/** Only people on the same network (or the same Tailscale) can open it. */
export const isHome = (host: string) =>
  HOME.test(host) || host.endsWith('.local') || host.endsWith('.ts.net') || !host.includes('.');
export type Reach = 'anywhere' | 'home' | 'here';
type Known = Pick<ServerInfo, 'urls' | 'secure_urls'> &
  Partial<Pick<ServerInfo, 'own_url' | 'link'>>;
/**
 * Invite link. An online room must be reachable by friends outside, with a working microphone: own
 * URL, invite link, current HTTPS, the host's HTTPS, and the LAN last.
 * In-person room: use the current URL if others can open it, otherwise the one the server provides.
 */
export function inviteUrl(
  room: Room,
  info: Known | null,
  loc: { origin: string; hostname: string; protocol: string },
): { url: string; onlyHere: boolean; reach: Reach } {
  const here = isLoopback(loc.hostname) ? null : loc.origin,
    secure = info?.secure_urls[0],
    plain = info?.urls.find((u) => !isLoopback(new URL(u).hostname));
  const base = isOnline(room)
      ? (info?.own_url ??
        info?.link ??
        (here && loc.protocol === 'https:' ? here : null) ??
        secure ??
        here ??
        plain)
      : (here ?? plain ?? secure),
    host = base ? new URL(base).hostname : '';
  return {
    url: `${(base ?? loc.origin).replace(/\/$/, '')}/r/${room.code}`,
    onlyHere: !base,
    reach: !base || isLoopback(host) ? 'here' : isHome(host) ? 'home' : 'anywhere',
  };
}
/**
 * Changing the room code: local rooms only, by members and above or the host owner. The real
 * decision is made on the server.
 */
export const mayRenew = (room: Room, me: Profile | undefined, host: string) =>
  room.is_local && (isLoopback(host) || (!!me && me.role !== 'guest'));
/** Accept a room code or a whole invite link. */
export const readCode = (s: string) =>
  (/\/r\/(\w+)/.exec(s)?.[1] ?? s).replace(/[^\dA-Za-z]/g, '').slice(0, 12);
