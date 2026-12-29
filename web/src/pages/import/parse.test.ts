import { expect, test } from 'vitest';
import {
  eta,
  guess,
  interleave,
  isArchive,
  listKind,
  listOf,
  merge,
  pair,
  platformOf,
  serverOf,
  urls,
  nameless,
  longerThan,
} from './parse';

test('從分享文字取出網址', () => {
  expect(urls('【末班車】 https://b23.tv/abc123 看看這個')).toEqual(['https://b23.tv/abc123']);
  expect(urls('https://youtu.be/a1\nhttps://youtu.be/b2, https://youtu.be/a1')).toEqual([
    'https://youtu.be/a1',
    'https://youtu.be/b2',
  ]);
  expect(urls('youtube.com/watch?v=x')).toEqual(['https://youtube.com/watch?v=x']);
  expect(urls('BV1xx411c7mD')).toEqual(['https://www.bilibili.com/video/BV1xx411c7mD']);
  expect(urls('海邊的電話亭')).toEqual([]);
});
test('長度上限', () => {
  expect([600_000, 601_400, 603_000, null, undefined].map((ms) => longerThan(ms, 10))).toEqual([
    false,
    false,
    true,
    false,
    false,
  ]);
});
test('平台', () => {
  expect(platformOf('https://m.youtube.com/x')).toBe('youtube');
  expect(platformOf('https://notyoutube.com/x')).toBe('other');
});
test('交錯', () => expect(interleave([1, 2, 3], [9])).toEqual([1, 9, 2, 3]));
test('檔案配對歌詞', () => {
  const r = pair([
    { name: 'a.flac', path: 'x/a.flac' },
    { name: 'a.lrc', path: 'x/a.lrc' },
    { name: 'a.txt', path: 'x/a.txt' },
    { name: 'a.mp4', path: 'y/a.mp4' },
    { name: 'b.jpg', path: 'b.jpg' },
  ]);
  expect(r.items.map((i) => [i.file.path, i.lyrics?.path])).toEqual([
    ['x/a.flac', 'x/a.lrc'],
    ['y/a.mp4', undefined],
  ]);
  expect(r.skipped).toBe(2);
});
test('檔名', () => {
  expect(guess('03. 林曉東 - 末班車之前.flac')).toEqual({ artist: '林曉東', title: '末班車之前' });
  expect(guess('夜の駅.mp3')).toEqual({ artist: '', title: '夜の駅' });
});
test('剩餘時間', () => {
  expect(eta(74_000)).toEqual({ unit: 'sec', n: 75 });
  expect(eta(200_000)).toEqual({ unit: 'min', n: 3 });
  expect(eta(9_100_000)).toEqual({ unit: 'hour', n: 2.5 });
});
test('播放清單', () => {
  for (const u of [
    'https://www.youtube.com/playlist?list=PL1',
    'https://www.youtube.com/@name',
    'https://space.bilibili.com/1/favlist?fid=2',
    'https://www.bilibili.com/list/ml1/',
  ])
    expect(listKind(u), u).toBe('list');
  for (const u of ['https://www.youtube.com/watch?v=a&list=PL1', 'https://youtu.be/a?list=PL1'])
    expect(listKind(u), u).toBe('one');
  for (const u of [
    'https://youtu.be/a?si=1',
    'https://www.bilibili.com/video/BV1xx411c7mD',
    'https://b23.tv/abc',
    'https://example.com/list/1',
  ])
    expect(listKind(u), u).toBeNull();
});
test('取出清單網址', () => {
  expect(listOf('https://youtu.be/a?list=PL1&si=x')).toBe(
    'https://www.youtube.com/playlist?list=PL1',
  );
  for (const u of [
    'https://youtu.be/a',
    'https://www.youtube.com/watch?v=a&list=RDa',
    'https://www.youtube.com/watch?v=a&list=WL',
    'https://example.com/?list=PL1',
  ])
    expect(listOf(u), u).toBeNull();
});
test('歌曲檔', () => {
  expect(isArchive('林曉東 - 末班車.KARA')).toBe(true);
  expect(isArchive('kara.mp3')).toBe(false);
});
test('較慢的結果不推動前幾列', () => {
  expect(merge([], [1, 2])).toEqual([1, 2]);
  expect(merge([1, 2, 3], [8, 9], 2)).toEqual([1, 2, 8, 3, 9]);
});
test('看不出是哪首歌的檔名', () => {
  for (const n of [
    'audio.mp3',
    'aaa.mp3',
    'track 01.wav',
    'Track_12.flac',
    '錄音.m4a',
    '錄音 (3).m4a',
    '新錄音 12.m4a',
    '20240131.mp3',
    '01.mp3',
    'New Recording 5.m4a',
    'BV1xx411c7mD.mp4',
    '3f2a9c81b7d4.mp3',
    'asdfgh.mp3',
    'untitled-1.wav',
  ])
    expect(nameless(n), n).toBe(true);
  for (const n of [
    '林曉東 - 末班車.mp3',
    '末班車.mp3',
    'Yesterday.mp3',
    '01 海邊的電話亭.flac',
    'Song 2 - Blur.mp3',
    '夏の終わりの駅.m4a',
    'Video Games.mp3',
    'BWV1007.mp3',
  ])
    expect(nameless(n), n).toBe(false);
});
test('songs, albums and playlists on a music server', () => {
  const at = 'library://0123456789ab';
  expect(serverOf(`${at}/7`)).toBe('0123456789ab');
  expect(listKind(`${at}/7`)).toBe(null);
  expect(listKind(`${at}/album/7`)).toBe('list');
  expect(listKind(`${at}/playlist/a%2Fb`)).toBe('list');
  expect(serverOf('https://a.org/library://0123456789ab/7')).toBe(null);
  // They come from the search, not from pasted text.
  expect(urls(`${at}/7`)).toEqual([]);
});
