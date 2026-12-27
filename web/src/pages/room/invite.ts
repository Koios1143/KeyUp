import type { Profile, Room, ServerInfo } from '@/lib/api/types';
import { isOnline } from '@/lib/rtc/topology';

const LOOPBACK = /^(localhost|127\.|\[?::1\]?$|0\.0\.0\.0)/;
export const isLoopback = (host: string) => LOOPBACK.test(host) || host.endsWith('.localhost');
const HOME =
  /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|169\.254\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|\[?(f[cd][\da-f]{2}|fe[89ab][\da-f]):)/i;
/** 只有同一個網路（或同一個 Tailscale）的人打得開。 */
export const isHome = (host: string) =>
  HOME.test(host) || host.endsWith('.local') || host.endsWith('.ts.net') || !host.includes('.');
export type Reach = 'anywhere' | 'home' | 'here';
type Known = Pick<ServerInfo, 'urls' | 'secure_urls'> &
  Partial<Pick<ServerInfo, 'own_url' | 'link'>>;
/**
 * 邀請連結。線上房間要讓外面的朋友也連得到，而且要能用麥克風：自己的網址、邀請連結、目前的 HTTPS、主機的 HTTPS，最後才是區網。
 * 現場的房間：目前網址別人也能開就用目前的，否則用伺服器提供的。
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
/** 換房號：只限本機房間，成員以上或主機本人。真正的判斷在伺服器。 */
export const mayRenew = (room: Room, me: Profile | undefined, host: string) =>
  room.is_local && (isLoopback(host) || (!!me && me.role !== 'guest'));
/** 接受房號或整段邀請連結。 */
export const readCode = (s: string) =>
  (/\/r\/(\w+)/.exec(s)?.[1] ?? s).replace(/[^\dA-Za-z]/g, '').slice(0, 12);
