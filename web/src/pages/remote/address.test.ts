import { expect, test } from 'vitest';
import { lanUrl, outside } from './address';

test('麥克風的網址略過外部網址與 localhost', () => {
  expect(
    lanUrl({
      secure_urls: [
        'https://sing.example.com',
        'https://localhost:7843',
        'https://192.168.1.20:7843',
      ],
    }),
  ).toBe('https://192.168.1.20:7843');
  expect(lanUrl({ secure_urls: ['https://sing.example.com'] })).toBeNull();
  expect(lanUrl(null)).toBeNull();
});
test('分得出區域網路與外部網址', () => {
  for (const h of ['192.168.1.20', '10.0.0.4', 'kara.local', '127.0.0.1', '100.80.1.2'])
    expect(outside(h)).toBe(false);
  for (const h of ['sing.example.com', 'abc.trycloudflare.com', '8.8.8.8'])
    expect(outside(h)).toBe(true);
});
