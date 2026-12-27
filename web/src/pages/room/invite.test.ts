import { describe, expect, it } from 'vitest';
import type { Room } from '@/lib/api/types';
import { inviteUrl, isHome } from './invite';

const at = (u: string) => {
  const x = new URL(u);
  return { origin: x.origin, hostname: x.hostname, protocol: x.protocol };
};
const online = { code: '583021', is_local: false } as Room,
  local = { code: '4827', is_local: true } as Room;
const info = {
  urls: ['http://localhost:7800', 'http://192.168.1.20:7800'],
  secure_urls: ['https://192.168.1.20:7843'],
};
const own = { ...info, own_url: 'https://sing.example.com', link: 'https://a-b.trycloudflare.com' },
  link = { ...info, link: own.link };

describe('invite address of an online room', () => {
  const go = (i: Parameters<typeof inviteUrl>[1], from = 'http://localhost:7800') => {
    const r = inviteUrl(online, i, at(from));
    return [r.url, r.reach];
  };
  it('own address, then the link, then https, then the local network', () => {
    expect(go(own)).toEqual(['https://sing.example.com/r/583021', 'anywhere']);
    expect(go(link, 'https://192.168.1.20:7843')).toEqual([
      'https://a-b.trycloudflare.com/r/583021',
      'anywhere',
    ]);
    expect(go(info, 'https://host.example.com')).toEqual([
      'https://host.example.com/r/583021',
      'anywhere',
    ]);
    expect(go(info)).toEqual(['https://192.168.1.20:7843/r/583021', 'home']);
    expect(go({ ...info, secure_urls: [] })).toEqual(['http://192.168.1.20:7800/r/583021', 'home']);
    expect(go({ urls: ['http://localhost:7800'], secure_urls: [] })).toEqual([
      'http://localhost:7800/r/583021',
      'here',
    ]);
    expect(
      go({ urls: ['http://localhost:7800'], secure_urls: ['https://localhost:7843'] })[1],
    ).toBe('here');
  });
  it('people at home keep the local address in the room of this host', () =>
    expect(inviteUrl(local, own, at('http://192.168.1.20:7800')).url).toBe(
      'http://192.168.1.20:7800/r/4827',
    ));
  it('tells home addresses apart', () => {
    for (const h of [
      '10.0.0.4',
      '172.16.0.1',
      '172.31.9.9',
      '192.168.0.2',
      '100.64.0.1',
      '100.127.0.1',
      'karaoke.local',
      'pc',
      'pc.tail1234.ts.net',
      '[fd00::1]',
      'fe80::1',
    ])
      expect(isHome(h), h).toBe(true);
    for (const h of ['172.32.0.1', '100.128.0.1', '8.8.8.8', 'sing.example.com', 'fdx.example.com'])
      expect(isHome(h), h).toBe(false);
  });
});
