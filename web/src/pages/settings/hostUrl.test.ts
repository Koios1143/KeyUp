import { expect, test } from 'vitest';
import { hostUrl } from './hostUrl';

test('補上通訊協定並去掉路徑', () => {
  expect(hostUrl('192.168.1.20:7800')).toEqual({ url: 'http://192.168.1.20:7800' });
  expect(hostUrl(' https://sing.example.com/settings/share?x=1 ')).toEqual({
    url: 'https://sing.example.com',
  });
  expect(hostUrl('sing.example.com:8443')).toEqual({ url: 'https://sing.example.com:8443' });
  expect(hostUrl('home-pc.tail1234.ts.net')).toEqual({ url: 'http://home-pc.tail1234.ts.net' });
});
test('公開網址不能用 http', () => {
  for (const u of [
    'http://sing.example.com',
    'http://8.8.8.8:7800',
    'http://172.32.0.1',
    'http://100.128.0.1',
  ])
    expect(hostUrl(u), u).toEqual({ error: 'insecure' });
});
test('私人位址', () => {
  for (const u of [
    'http://10.0.0.5',
    'http://172.16.0.1',
    'http://100.100.3.4:7800',
    'http://karaoke.local:7800',
    'http://localhost:7800',
    'http://[fd12::1]:7800',
  ])
    expect(hostUrl(u), u).toEqual({ url: new URL(u).origin });
});
test('無法使用的輸入', () => {
  for (const u of ['', '家裡', 'my pc', 'ftp://10.0.0.1', 'http://a:b@10.0.0.1', '123456'])
    expect('error' in hostUrl(u), u).toBe(true);
});
