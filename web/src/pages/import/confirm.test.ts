import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import {
  api,
  ApiFail,
  songFix,
  type ImportJob,
  type LyricCandidate,
  type SongReview,
} from '@/lib/api';
import { session } from '@/lib/state/session.svelte';
import { toasts } from '@/lib/state/toast.svelte';
import {
  bodyOf,
  brief,
  confirm,
  confirmMany,
  discard,
  doubtsOn,
  Edit,
  editOf,
  firstLines,
  firstTime,
  langUnsure,
  needsArtist,
  renamed,
  search,
  sendable,
} from './confirm.svelte';
import { reviews, waiting } from './reviews.svelte';
import { missingToHear } from './listening.svelte';
import { imports } from './store.svelte';

const review = (x: Partial<SongReview> = {}): SongReview => ({
  title: '巷口',
  artist: '小島',
  lang: 'zh',
  duration_ms: 200000,
  lyrics: null,
  others: [],
  guesses: [],
  heard: false,
  doubts: [],
  query: '巷口 小島',
  can_transcribe: true,
  original: 'original.flac',
  ...x,
});
const job = (id: string, x: Partial<ImportJob> = {}): ImportJob => ({
  id,
  title: '影片標題',
  artist: '',
  state: 'running',
  mode: 'full',
  temporary: false,
  for_room: false,
  notes: [],
  stages: [],
  progress: 0.3,
  created_at: 1,
  requested_by: 'me',
  review: review(),
  ...x,
});
const other = { origin: 'qq', external_id: '7' } as LyricCandidate,
  as = (role: string) => {
    session.me = { profile: { id: 'me', role } } as never;
  };
beforeEach(() => {
  as('owner');
  vi.spyOn(api, 'imports').mockResolvedValue([]);
});
afterEach(() => {
  reviews.set([]);
  toasts.items = [];
  session.me = null;
  vi.restoreAllMocks();
  vi.useRealTimers();
});

test('沒有改動時送出空的內容', () => {
  const r = review(),
    e = new Edit();
  expect(bodyOf(r, e)).toEqual({});
  e.title = ' 巷口 ';
  e.artist = '小島';
  expect(bodyOf(r, e)).toEqual({});
  expect(renamed(r, e)).toBe(false);
});
test('只送改過的欄位，貼上的歌詞優先於選擇的來源', () => {
  const r = review(),
    e = new Edit();
  e.artist = '';
  e.candidate = other;
  expect(bodyOf(r, e)).toEqual({ artist: '', candidate: { origin: 'qq', external_id: '7' } });
  e.text = '第一句\n第二句';
  expect(bodyOf(r, e)).toEqual({ artist: '', lyrics: '第一句\n第二句' });
});
test('語言改過才送出，不確定時提醒', () => {
  const r = review({ lang: 'unknown' }),
    e = new Edit();
  expect(langUnsure(r, e)).toBe(true);
  expect(langUnsure(review(), e)).toBe(false);
  e.lang = 'yue';
  expect(langUnsure(r, e)).toBe(false);
  expect(bodyOf(r, e)).toEqual({ lang: 'yue' });
  expect(bodyOf(review({ lang: 'yue' }), e)).toEqual({});
});
test('改過的欄位不再提醒', () => {
  const r = review({ doubts: ['artist_unsure', 'length_differs'] }),
    e = new Edit();
  expect(doubtsOn(r, e, 'artist')).toEqual(['artist_unsure']);
  expect(doubtsOn(r, e, 'title')).toEqual([]);
  e.artist = '新的';
  e.candidate = other;
  expect(doubtsOn(r, e, 'artist')).toEqual([]);
  expect(doubtsOn(r, e, 'lyrics')).toEqual([]);
});
test('貼上的 LRC 顯示文字並找出第一句的時間', () => {
  const t = '[ti:歌]\n[00:12.50]第一句\n[00:15.00]<00:15.10>第二<00:15.50>句';
  expect(firstLines(t)).toEqual(['第一句', '第二句']);
  expect(firstTime(t)).toBe(12500);
  expect(firstTime('只有文字')).toBeNull();
});
test('匯入的人只看到自己的，擁有者看到全部，失敗與取消的不列', () => {
  reviews.set([
    job('b', { requested_by: 'x', created_at: 2 }),
    job('a'),
    job('c', { state: 'failed' }),
  ]);
  expect(reviews.mine.map((j) => j.id)).toEqual(['a', 'b']);
  as('guest');
  expect(reviews.mine.map((j) => j.id)).toEqual(['a']);
  expect(waiting(job('d', { review: null }))).toBe(false);
});
test('確認後離開清單，修改不會留到下一次', async () => {
  const j = job('ok');
  reviews.set([j]);
  editOf('ok').title = '新歌名';
  const send = vi
    .spyOn(api, 'confirmImport')
    .mockResolvedValue({ ...j, title: '新歌名', review: null });
  expect(await confirm(j)).toBe(true);
  expect(send).toHaveBeenCalledWith('ok', { title: '新歌名' });
  expect(reviews.mine).toEqual([]);
  expect(editOf('ok').title).toBeNull();
});
test('確認失敗時保留修改', async () => {
  const j = job('no');
  reviews.set([j]);
  editOf('no').title = '新歌名';
  vi.spyOn(api, 'confirmImport').mockRejectedValue(
    new ApiFail({ code: 'offline', message: '', retryable: true }, 0),
  );
  expect(await confirm(j)).toBe(false);
  expect(reviews.mine).toHaveLength(1);
  expect(editOf('no').title).toBe('新歌名');
  expect(editOf('no').busy).toBe(false);
});
test('一次確認多首：改過的個別送出，失敗的留下', async () => {
  const l = [job('m1'), job('m2'), job('m3')];
  reviews.set(l);
  editOf('m1').artist = '別人';
  const one = vi.spyOn(api, 'confirmImport').mockResolvedValue({ ...l[0], review: null }),
    many = vi.spyOn(api, 'confirmImports').mockResolvedValue([
      { id: 'm2', job: { ...l[1], review: null } },
      { id: 'm3', error: { code: 'forbidden', message: '', retryable: false } },
    ]);
  await confirmMany(l);
  expect(one).toHaveBeenCalledWith('m1', { artist: '別人' });
  expect(many).toHaveBeenCalledWith(['m2', 'm3']);
  expect(reviews.mine.map((j) => j.id)).toEqual(['m3']);
  expect(toasts.items).toHaveLength(2);
});
test('待唱清單中的歌不能刪除，留在清單', async () => {
  const j = job('q');
  reviews.set([j]);
  vi.spyOn(api, 'cancelImport').mockRejectedValue(
    new ApiFail({ code: 'conflict', message: '', retryable: false }, 409),
  );
  expect(await discard(j)).toBe(false);
  expect(reviews.mine).toHaveLength(1);
  expect(toasts.items[0].text).toContain('待唱清單');
});
test('關鍵字原樣送出，用歌名搜尋時分開送出', async () => {
  const j = job('s'),
    e = editOf('s'),
    find = vi.spyOn(api, 'searchLyrics').mockResolvedValue({ candidates: [other], failed: [] });
  e.query = ' 自己的關鍵字 ';
  await search(j);
  expect(find).toHaveBeenLastCalledWith('s', { query: '自己的關鍵字' });
  expect(e.found?.candidates).toEqual([other]);
  expect(e.title).toBeNull();
  e.title = '新歌名';
  await search(j, true);
  expect(find).toHaveBeenLastCalledWith('s', { title: '新歌名', artist: '小島' });
  expect(e.query).toBe('新歌名 小島');
});
test('離開匯入頁後用一則通知帶回去；直接點唱的與演唱時不通知', () => {
  vi.useFakeTimers();
  let path = '/';
  const go = vi.fn(),
    end = reviews.watch({ path: () => path, go });
  reviews.expect(job('n1'));
  reviews.expect(job('n2'));
  reviews.put(job('n1'));
  reviews.put(job('n2'));
  reviews.put(job('n3'));
  vi.advanceTimersByTime(1500);
  expect(toasts.items).toHaveLength(1);
  expect(toasts.items[0].text).toContain('2');
  toasts.items[0].action!.run();
  expect(go).toHaveBeenCalledWith('/import');
  path = '/stage';
  reviews.expect(job('n4'));
  reviews.put(job('n4'));
  vi.advanceTimersByTime(1500);
  expect(toasts.items).toHaveLength(1);
  end?.();
  void imports;
});
test('重跑時換成新的工作，舊的離開清單', async () => {
  imports.jobs = [];
  const j = job('old', { state: 'done' });
  imports.put(j);
  editOf('old').title = '新歌名';
  vi.spyOn(api, 'confirmImport').mockResolvedValue({
    ...j,
    id: 'new',
    state: 'running',
    review: null,
  });
  expect(await confirm(j)).toBe(true);
  expect(reviews.mine).toEqual([]);
  expect(imports.jobs.map((x) => x.id)).toEqual(['new']);
  expect(editOf('old').title).toBeNull();
  imports.jobs = [];
});
test('聽寫要下載的項目：有任何能聽這個語言的模型就不用', () => {
  const item = (id: string, tasks: string[], state = 'missing') =>
      ({ id, name: id, tasks, state, bytes: 1 }) as never,
    plan = {
      items: [
        item('sep', ['separation']),
        item('asr', ['asr.ja', 'asr.zh']),
        item('vad', ['vad']),
        item('python-env', []),
      ],
    };
  expect(missingToHear(plan, [], 'ja').map((i) => i.id)).toEqual(['asr', 'vad', 'python-env']);
  expect(missingToHear(plan, [{ state: 'ready', tasks: ['asr.ja'] }], 'ja')).toEqual([]);
  expect(missingToHear(plan, [{ state: 'ready', tasks: ['asr.ja'] }], 'zh')).toHaveLength(3);
  expect(missingToHear(plan, [], 'nan')).toEqual([]);
});
test('檔案沒有歌曲資訊：歌名必填，歌手要填或明確選擇「歌手不明」', () => {
  const r = review({ title: '', artist: '' }),
    e = new Edit();
  expect(sendable(r, e)).toBe(false);
  expect(brief(r, e)).toBe('需要填入歌名');
  e.title = '新歌';
  expect(sendable(r, e)).toBe(false);
  expect(needsArtist(r, e)).toBe(true);
  expect(brief(r, e)).toBe('需要填入歌手');
  e.unknown = true;
  expect(sendable(r, e)).toBe(true);
  expect(bodyOf(r, e)).toEqual({ title: '新歌', artist: '' });
  e.artist = '某人';
  e.unknown = false;
  expect(bodyOf(r, e)).toEqual({ title: '新歌', artist: '某人' });
});
test('一次確認時略過沒有歌名或歌手的歌', async () => {
  reviews.set([job('ok'), job('bare', { review: review({ title: '', artist: '' }) })]);
  const all = vi.spyOn(api, 'confirmImports').mockResolvedValue([]),
    one = vi.spyOn(api, 'confirmImport');
  await confirmMany(reviews.mine);
  expect(all).toHaveBeenCalledWith(['ok']);
  expect(one).not.toHaveBeenCalled();
});
test('歌曲庫裡的歌用自己的方式搜尋', async () => {
  const find = vi.spyOn(songFix, 'search').mockResolvedValue({ candidates: [other], failed: [] }),
    own = vi.spyOn(api, 'searchLyrics');
  await search({
    id: 'song:s1',
    song_id: 's1',
    mode: 'full',
    review: review(),
    find: (b) => songFix.search('s1', b),
  });
  expect(find).toHaveBeenCalledWith('s1', { query: '巷口 小島' });
  expect(own).not.toHaveBeenCalled();
  expect(editOf('song:s1').found?.candidates).toEqual([other]);
});
