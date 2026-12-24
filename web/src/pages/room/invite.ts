import type { Profile, Room, ServerInfo } from '@/lib/api/types';
import { isOnline } from '@/lib/rtc/topology';

const LOOPBACK = /^(localhost|127\.|\[?::1\]?$|0\.0\.0\.0)/;
export const isLoopback = (host: string) => LOOPBACK.test(host) || host.endsWith('.localhost');
/** 邀請連結。目前網址別人也能開就用目前的；否則用伺服器提供的網址。線上房間要用麥克風，優先 HTTPS。 */
export function inviteUrl(room: Room, info: Pick<ServerInfo, 'urls' | 'secure_urls'> | null, loc: { origin: string; hostname: string; protocol: string }): { url: string; onlyHere: boolean } {
  const here = isLoopback(loc.hostname) ? null : loc.origin, secure = info?.secure_urls[0], plain = info?.urls.find((u) => !isLoopback(new URL(u).hostname));
  const base = isOnline(room) ? ((here && loc.protocol === 'https:' ? here : null) ?? secure ?? here ?? plain) : (here ?? plain ?? secure);
  return { url: `${(base ?? loc.origin).replace(/\/$/, '')}/r/${room.code}`, onlyHere: !base };
}
/** 換房號：只限本機房間，成員以上或主機本人。真正的判斷在伺服器。 */
export const mayRenew = (room: Room, me: Profile | undefined, host: string) => room.is_local && (isLoopback(host) || (!!me && me.role !== 'guest'));
/** 接受房號或整段邀請連結。 */
export const readCode = (s: string) => (/\/r\/(\w+)/.exec(s)?.[1] ?? s).replace(/[^\dA-Za-z]/g, '').slice(0, 12);
