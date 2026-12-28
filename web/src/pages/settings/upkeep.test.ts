import { describe, expect, it } from 'vitest';
import { find, SECTIONS, canOpen } from './sections';
import { limited, proxyOk } from './proxy';
import { groups, part, sameDisk } from './storage';

const use = {
  categories: [
    { id: 'video', bytes: 5 },
    { id: 'stems', bytes: 3 },
    { id: 'models', bytes: 7 },
    { id: 'tools', bytes: 1 },
    { id: 'recordings', bytes: 0 },
    { id: 'uploads', bytes: 2 },
    { id: 'database', bytes: 1 },
    { id: 'something-new', bytes: 4 },
  ],
  total: 23,
  library_free: 1e11,
  data_free: 1e11 + 1e6,
};
describe('storage', () => {
  it('merges the categories, keeps unknown ones and leaves out empty ones', () => {
    const g = groups(use);
    expect(g).toEqual([
      { id: 'songs', bytes: 8 },
      { id: 'models', bytes: 8 },
      { id: 'cache', bytes: 2 },
      { id: 'other', bytes: 5 },
    ]);
    expect(g.reduce((n, x) => n + x.bytes, 0)).toBe(use.total);
    expect(part(use, 'video')).toBe(5);
    expect(part(use, 'original')).toBe(0);
  });
  it('knows when both folders are on one disk', () => {
    expect(sameDisk(use)).toBe(true);
    expect(sameDisk({ ...use, data_free: 4e10 })).toBe(false);
    expect(sameDisk({ ...use, data_free: null })).toBe(true);
  });
});
describe('proxy', () => {
  it('needs a scheme that the server knows', () => {
    for (const v of [
      '',
      'http://127.0.0.1:8080',
      'https://a.example',
      'socks5://127.0.0.1:1080',
      'socks5h://u:p@h:1',
    ])
      expect(proxyOk(v), v).toBe(true);
    for (const v of ['127.0.0.1:8080', 'localhost:8080', 'ftp://a', 'http://'])
      expect(proxyOk(v), v).toBe(false);
  });
  it('only http reaches every site', () => {
    expect(limited('http://a:1')).toBe(false);
    expect(limited('HTTP://a:1')).toBe(false);
    expect(limited('https://a:1')).toBe(true);
    expect(limited('socks5://a:1')).toBe(true);
    expect(limited('')).toBe(false);
  });
});
describe('who sees the API settings', () => {
  const api = SECTIONS.find((s) => s.id === 'api')!,
    models = SECTIONS.find((s) => s.id === 'models')!;
  it('members only see their own part', () => {
    expect([
      canOpen(api, true, false),
      canOpen(api, false, true),
      canOpen(api, false, false),
      canOpen(models, false, true),
    ]).toEqual([true, true, false, false]);
    expect(find('憑證', false, true).map((x) => x.id)).toContain('tokens');
    expect(find('憑證', false, false).map((x) => x.id)).not.toContain('tokens');
    expect(find('公開', false, true).map((x) => x.id)).not.toContain('f_public_api');
  });
});
