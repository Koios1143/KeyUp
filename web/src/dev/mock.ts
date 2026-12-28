/**
 * `pnpm mock`: view the interface without a server. Everything is fictional demo data and is not
 * part of production builds.
 */
import { ApiFail, useMock } from '@/lib/api/client';
import type {
  ImportJob,
  Me,
  Performance,
  Profile,
  ProfileStats,
  Room,
  SearchHit,
  ServerInfo,
  Song,
} from '@/lib/api/types';
import { DEFAULT_PREFS } from '@/lib/state/prefs.svelte';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { roomApi, roomSend, setupRoom } from './mock-room';
import { editorMock } from './mock-editor';
import { mockChart, profileMock, rankOf, UNHANDLED } from './mock-profile';
import { stageMock } from '@/stage/demo/mock';
import { systemMock } from './mock-system';
import { takeMock } from './mock-take';
import { queueSend, setupQueue } from './mock-queue';
import { mockBackgrounds } from './mock-backgrounds';
import { mockBeats, mockLibrary, real, realMe, SHOWN } from './mock-library';

const now = Date.now();
const RAW: [string, string, Song['lang'], number, number, string][] = [
  ['末班車之前', '林曉東', 'zh', 238, 92, '#5b7fd6'],
  ['夏の終わりの駅', '青木ミナ', 'ja', 254, 128, '#e58a4e'],
  ['Paper Lanterns', 'North Harbour', 'en', 201, 104, '#d8564b'],
  ['海邊的電話亭', '陳以安', 'zh', 267, 78, '#3fa79a'],
  ['한밤의 정류장', '서윤', 'ko', 219, 116, '#8a6fd1'],
  ['港邊的燈', '蔡明峰', 'nan', 245, 84, '#c99a3c'],
  ['半島的雨', '何詠琪', 'yue', 262, 74, '#4a94b8'],
  ['星をかぞえて', 'ハルカゼ', 'ja', 228, 142, '#d66a9c'],
  ['Slow Satellites', 'Ada Winter', 'en', 243, 88, '#6c8f4e'],
  ['紅色腳踏車', '小島樂團', 'zh', 196, 134, '#c4453f'],
  ['雨のプラットホーム', '青木ミナ', 'ja', 271, 96, '#5679a8'],
  ['第三個路口', '林曉東', 'zh', 233, 100, '#a97a55'],
  ['Midnight Bakery', 'The Quiet Hours', 'en', 188, 122, '#d99e3a'],
  ['봄의 끝에서', '서윤', 'ko', 236, 90, '#c07d95'],
  ['一百零八層', '林曉東與小島樂團合唱並由許多朋友協力演出', 'zh', 291, 110, '#4d6d62'],
  ['風の通り道', 'ハルカゼ', 'ja', 240, 118, '#7aa65a'],
  ['天光之前', '蔡明峰', 'nan', 251, 80, '#8f5fb0'],
  ['玻璃海', '陳以安', 'zh', 224, 98, '#3b8fcf'],
  ['Harbor Radio', 'North Harbour', 'en', 210, 126, '#b8483c'],
  ['花火のあと', '青木ミナ', 'ja', 263, 136, '#d47a2f'],
];
/** Draw distinguishable covers with gradients and simple shapes. */
function art(i: number, color: string) {
  const c = document.createElement('canvas');
  c.width = 960;
  c.height = 540;
  const g = c.getContext('2d')!;
  let s = i * 7919 + 13;
  const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const sky = g.createLinearGradient(0, 0, 0, 540);
  sky.addColorStop(0, color);
  sky.addColorStop(1, '#16161c');
  g.fillStyle = sky;
  g.fillRect(0, 0, 960, 540);
  g.globalAlpha = 0.9;
  g.fillStyle = '#fff4dc';
  g.beginPath();
  g.arc(180 + r() * 600, 130 + r() * 90, 34 + r() * 40, 0, 7);
  g.fill();
  for (let k = 0; k < 4; k++) {
    g.globalAlpha = 0.35 + k * 0.17;
    g.fillStyle = k % 2 ? '#0d0e14' : '#1d2030';
    g.beginPath();
    g.moveTo(0, 540);
    const b = 260 + k * 60,
      f = 0.004 + r() * 0.008,
      p = r() * 9;
    for (let x = 0; x <= 960; x += 12)
      g.lineTo(x, b + Math.sin(x * f + p) * 38 + Math.sin(x * f * 3.1 + p) * 12);
    g.lineTo(960, 540);
    g.fill();
  }
  g.globalAlpha = 0.8;
  for (let k = 0; k < 40; k++) {
    g.fillStyle = r() > 0.5 ? '#ffd9a0' : color;
    g.fillRect(r() * 960, 380 + r() * 150, 3, 3 + r() * 9);
  }
  return c.toDataURL('image/jpeg', 0.85);
}
export const songs: Song[] = RAW.map(([title, artist, lang, sec, bpm, color], i) => ({
  id: `song${i}`,
  title,
  artist,
  mode: 'full',
  temporary: false,
  away: false,
  hide_lyrics: false,
  confirmed: true,
  album: null,
  year: 2020 + (i % 6),
  lang,
  duration_ms: sec * 1000,
  bpm,
  musical_key: null,
  tags: [],
  color,
  source: { platform: i % 3 ? 'youtube' : 'bilibili', uploader: '示範資料' },
  stems: { original: { path: 'original.flac', mime: 'audio/flac', bytes: 3e7, gain_db: 0 } },
  video: null,
  cover: { path: art(i, color), mime: 'image/jpeg', bytes: 5e4, gain_db: 0 },
  preview_ms: 62000,
  sections: [{ kind: 'chorus', start_ms: 62000, end_ms: 90000 }],
  range: { low: 50 + (i % 9), high: 71 + (i % 8), p10: 54 + (i % 9), p90: 66 + (i % 8) },
  difficulty: 2 + ((i * 1.7) % 7),
  parts: i % 7 === 2 ? 2 : 1,
  readiness: {
    playable: true,
    stems: i !== 9,
    lyrics: i !== 9,
    timing: i !== 9,
    melody: i !== 9 && i !== 12,
    video: true,
  },
  quality: {
    lyrics: 0.94,
    timing: 0.9,
    melody: 0.88,
    origin: 'lrclib',
    needs_review: i === 5,
    conflicts: i === 5 ? 3 : 0,
  } as Song['quality'],
  added_at: now - i * 864e5,
  play_count: (i * 5) % 13,
  last_played_at: now - i * 36e5,
}));
mockLibrary(songs);
/** ?simplesong: two songs are in simple mode */
if (new URLSearchParams(location.search).has('simplesong'))
  for (const i of [1, 2])
    Object.assign(songs[i], {
      mode: 'simple',
      difficulty: null,
      range: null,
      readiness: { ...songs[i].readiness, stems: false, timing: false, melody: false },
    });
/** ?library: a few songs are stored on the library computer and not downloaded yet */
if (new URLSearchParams(location.search).has('library'))
  for (const i of [1, 4, 7])
    Object.assign(songs[i], {
      away: true,
      stems: {},
      readiness: {
        ...songs[i].readiness,
        playable: false,
        lyrics: false,
        timing: false,
        video: false,
      },
    });
const person = (
  id: string,
  name: string,
  color: string,
  role: Profile['role'],
  level: number,
): Profile => ({
  id,
  name,
  role,
  bio: '',
  card: { layout: 'banner', color, pattern: 'waves', badges: ['first_song'] },
  has_pin: role === 'owner',
  pending: false,
  level,
  created_at: now - 9e9,
  last_seen_at: now,
});
export const profiles = [
  realMe(person('p1', '小恩', '#9ccaff', 'owner', 12)),
  person('p2', '阿哲', '#ffc9d6', 'member', 7),
  person('p3', 'Mika', '#ffd99c', 'member', 21),
  person('p4', '訪客', '#c6c6cc', 'guest', 1),
];
export const performances: Performance[] = Array.from({ length: 26 }, (_, i) => {
  const s = songs[(i * 3) % RAW.length],
    total = 71 + ((i * 137) % 271) / 10,
    p = profiles[i % 3];
  return {
    id: `perf${i}`,
    song_id: s.id,
    song_title: s.title,
    song_artist: s.artist,
    profile_id: i < 14 ? 'p1' : p.id,
    part: 'a',
    key: (i % 5) - 2,
    rate: 1,
    partners: [],
    personal_best: i % 4 === 0,
    sung_at: now - i * 7e7,
    score: {
      total,
      rank: rankOf(total),
      bonus: 1.4,
      breakdown: {
        pitch: total + 2,
        stability: total - 6,
        expression: total - 3,
        rhythm: total + 1,
        long_tone: total - 8,
        technique: 58,
      },
      max_combo: 24,
      coverage: 1,
      difficulty: 'normal',
      trace_hop_ms: 20,
      trace: [],
      techniques: [],
      lines: [],
    },
  };
});
const stats: ProfileStats = {
  songs_sung: 214,
  unique_songs: 96,
  sing_time_ms: 48.2 * 36e5,
  average_score: 85.3,
  best_score: 97.4,
  xp: 4120,
  xp_next_level: 5000,
  streak_days: 4,
  range: { low: 45, high: 72, p10: 50, p90: 66 },
  averages: { pitch: 88, stability: 81, expression: 84, rhythm: 90, long_tone: 77, technique: 62 },
  top_artists: [
    { name: '林曉東', count: 31 },
    { name: '青木ミナ', count: 24 },
    { name: '陳以安', count: 17 },
  ],
  weekly: [3, 6, 2, 8, 5, 9, 4, 7, 11, 6, 8, 5],
} as ProfileStats;
const features = {
  microphone: true,
  phone_mic: !new URLSearchParams(location.search).has('nophonemic'),
  scoring: true,
  video: true,
  phone_remote: true,
  online_rooms: !new URLSearchParams(location.search).has('noonline'),
  online_import: true,
  accounts: true,
  guests: true,
  recording: true,
  public_api: true,
  approve_accounts: true,
};
const info: ServerInfo = {
  name: '客廳',
  host_name: 'KeyUp',
  version: '0.1.0',
  outside: new URLSearchParams(location.search).has('outside'),
  setup_done: !location.search.includes('setup'),
  features,
  urls: ['http://192.168.1.20:7800'],
  secure_urls: ['https://192.168.1.20:7843'],
  native_audio: false,
  ice_servers: [],
};
const me: Me = {
  profile: profiles[0],
  singer: { guide_level: 0.2, fill_in: true, save_recordings: false, public_scores: true },
  ui: DEFAULT_PREFS,
  favorites: ['song1', 'song3', 'song7'],
  failed_logins: location.search.includes('badpin') ? { count: 3, last_at: now - 36e5 } : null,
  pin_weak: location.search.includes('weakpin'),
};
const jobs: ImportJob[] = [
  {
    id: 'j1',
    song_id: 'song9',
    title: '紅色腳踏車',
    artist: '小島樂團',
    state: 'running',
    mode: 'full',
    temporary: false,
    for_room: false,
    progress: 0.46,
    eta_ms: 74000,
    created_at: now,
    notes: [],
    stages: [
      { stage: 'fetch', state: 'done', progress: 1 },
      { stage: 'separate', state: 'running', progress: 0.6 },
      { stage: 'lyrics', state: 'done', progress: 1 },
      { stage: 'transcribe', state: 'pending', progress: 0 },
      { stage: 'align', state: 'pending', progress: 0 },
      { stage: 'melody', state: 'pending', progress: 0 },
    ] as ImportJob['stages'],
  },
];
const hits = (q: string): SearchHit[] =>
  songs.slice(0, 8).map((s, i) => ({
    platform: i % 2 ? 'bilibili' : 'youtube',
    external_id: `x${i}`,
    url: `https://example.com/${i}`,
    title: `${q || s.title}　${s.artist}　官方影片`,
    uploader: s.artist,
    duration_ms: s.duration_ms,
    thumbnail: s.cover!.path,
    views: 120000 * (i + 1),
    song_id: i === 2 ? s.id : null,
  }));

export function install() {
  const stage = stageMock({ songs, profiles, performances }),
    people = profileMock({ songs, profiles, performances, me, stats }),
    takes = takeMock({ songs, profiles, performances }),
    editor = editorMock({ songs, unhandled: UNHANDLED, chartOf: mockChart }),
    system = systemMock({ info, me, profiles, songs, jobs, hits });
  // ?empty (no songs, playlists or results), ?fail=/songs (requests to this path fail),
  // ?slow=/songs (loading forever)
  const flags = new URLSearchParams(location.search),
    empty = flags.has('empty');
  useMock(async (method, url, body, io) => {
    await new Promise((r) => setTimeout(r, 60));
    const u = new URL(url, 'http://x'),
      p = u.pathname,
      q = u.searchParams,
      id = p.split('/')[2];
    if (flags.get('slow') && p.startsWith(flags.get('slow')!)) await new Promise(() => {});
    if (flags.get('fail') && p.startsWith(flags.get('fail')!))
      throw new ApiFail({ code: 'offline', message: 'mock', retryable: true }, 0);
    if (empty && method === 'GET') {
      if (p === '/songs') return { items: [], total: 0, next_cursor: null };
      if (['/imports', '/playlists'].includes(p) || /\/(performances|leaderboard)$/.test(p))
        return [];
    }
    if (method === 'POST' && /^\/songs\/[^/]+\/report$/.test(p)) {
      const x = songs.find((s) => s.id === id);
      if (x) x.quality = { ...x.quality, needs_review: true };
      return undefined;
    }
    const tk = await takes(method, p, body);
    if (tk !== undefined) return tk;
    const ed = await editor(method, p, body, io);
    if (ed !== UNHANDLED) return ed;
    if (p === '/skins') return { active: { id: null, off: [] }, items: [] };
    const bg = await mockBackgrounds(method, p, body);
    if (bg !== UNHANDLED) return bg;
    const onStage = method === 'GET' ? await stage.api(p) : undefined;
    if (onStage !== undefined) return onStage;
    const sys = await system(method, p, q, body);
    if (sys !== UNHANDLED) return sys;
    const own = await roomApi(method, p, body);
    if (own !== undefined) return own;
    const mine = await people(method, p, q, body);
    if (mine !== UNHANDLED) return mine;
    if (p === '/info') return structuredClone(info);
    if (p === '/me') {
      if (method === 'PATCH') Object.assign(me, body);
      return me;
    }
    if (p === '/songs') {
      let r = songs.slice(0, SHOWN);
      const text = (q.get('q') ?? '').toLowerCase();
      if (text) r = r.filter((s) => (s.title + s.artist).toLowerCase().includes(text));
      if (q.get('lang')) r = r.filter((s) => s.lang === q.get('lang'));
      const f = q.get('filter');
      if (f === 'favorites') r = r.filter((s) => me.favorites.includes(s.id));
      if (f === 'review') r = r.filter((s) => s.quality.needs_review);
      if (f === 'unsung') r = r.filter((s) => !s.play_count);
      const k = q.get('sort');
      if (real && (k === 'recent' || !k))
        r.sort((a, b) => (b.last_played_at ?? 0) - (a.last_played_at ?? 0));
      if (k === 'title') r.sort((a, b) => a.title.localeCompare(b.title, 'zh-Hant'));
      if (k === 'artist') r.sort((a, b) => a.artist.localeCompare(b.artist, 'zh-Hant'));
      if (k === 'difficulty') r.sort((a, b) => (a.difficulty ?? 0) - (b.difficulty ?? 0));
      const at = Number(q.get('cursor')) || 0,
        size = Number(q.get('limit')) || r.length;
      return {
        items: r.slice(at, at + size),
        total: r.length,
        next_cursor: at + size < r.length ? String(at + size) : null,
      };
    }
    if (p.endsWith('/beats')) return mockBeats(songs.find((s) => s.id === id)!);
    if (/^\/songs\/[^/]+$/.test(p)) return songs.find((s) => s.id === id);
    if (p.endsWith('/leaderboard'))
      return performances
        .filter((x) => x.song_id === id)
        .sort((a, b) => b.score!.total - a.score!.total);
    if (p === '/profiles') return profiles;
    if (/^\/profiles\/[^/]+$/.test(p)) return profiles.find((x) => x.id === id);
    if (p.endsWith('/stats')) return stats;
    if (p.endsWith('/performances')) return performances.filter((x) => x.profile_id === id);
    if (p.startsWith('/performances/')) return performances.find((x) => x.id === id);
    if (p === '/imports') return jobs;
    if (p === '/search') return hits(q.get('q') ?? '');
    if (p.startsWith('/me/favorites')) return undefined;
    if (p.endsWith('/chart')) return mockChart(songs.find((s) => s.id === id)!);
    return [];
  });
  const item = (i: number, who: Profile) => ({
    id: `q${i}`,
    song: songs[i],
    requested_by: who,
    singers: [{ part: 'a' as const, profile: who }],
    key: 0,
    rate: 1,
    relay: null,
    record: false,
    unrecorded: [],
    reactions: true,
    scoring: true,
    added_at: now,
    job_id: null as string | null,
    keep: false,
  });
  const r: Room = {
    id: 'r',
    code: '482715',
    is_local: true,
    shared_mic: new URLSearchParams(location.search).has('shared'),
    name: '客廳',
    history: [],
    round: 0,
    tonight: [],
    queue_locked: false,
    can_undo: false,
    party: {
      fair_queue: true,
      can_skip: 'members',
      can_insert: 'members',
      can_reorder: 'members',
      can_control: 'members',
      can_sing: 'everyone',
      can_clear: 'members',
      can_lock: 'members',
      can_once: 'everyone',
      can_import: 'members',
      start_countdown_s: 4,
      host_name: 'KeyUp',
      singer_defaults: { guide_level: 0.15, fill_in: false },
      allow_duplicates: true,
      max_per_person: null,
      max_queue: 20,
      max_list_songs: 5,
      max_song_minutes: 30,
      keep_requests: false,
      autoplay: true,
      show_result_ms: 12000,
      reactions: 'full',
      stage_tuning: 'person',
    },
    mode: 'local',
    phase: 'singing',
    host: 'm1',
    members: profiles.map(
      (x, i) =>
        ({
          id: `m${i + 1}`,
          kind: i ? 'remote' : 'stage',
          profile: x,
          mic: i < 2,
          connected: true,
          order: i,
        }) as Room['members'][number],
    ),
    queue: [item(3, profiles[1]), item(7, profiles[2]), item(12, profiles[0])],
    current: item(1, profiles[2]),
    transport: {
      playing: true,
      position_ms: 41000,
      at: now,
      rate: 1,
      key: 0,
      mix: { instrumental: 1, lead: 0.2, backing: 0.7, mic: 1 },
      fill_in: true,
    },
    mics: [],
    phone_mics: [],
    feedback: { setting: null, active: [] },
    revision: 1,
  };
  if (location.search.includes('idle')) {
    r.queue = [];
    r.current = null;
    r.phase = 'idle';
  }
  room.room = r;
  room.memberId = 'm1';
  room.online = true;
  // ?new: a friend who has not signed in yet opens the invite link
  if (new URLSearchParams(location.search).has('new'))
    setTimeout(() => {
      session.me = null;
    }, 300);
  setupRoom(profiles, me, item);
  setupQueue(songs, profiles, me, item);
  if (flags.has('begin'))
    room.room!.members = room.room!.members.map((m) =>
      m.kind === 'stage' ? { ...m, kind: 'remote' } : m,
    );
  room.send = (m) => {
    // ?begin: like a real server, the preparing screen appears a moment after the stage connects.
    if (m.type === 'enqueue' && flags.has('begin'))
      setTimeout(() => {
        const y = room.room!;
        if (y.current) return;
        y.current = y.queue.shift() ?? null;
        y.phase = 'ready';
        y.transport = { ...y.transport, playing: false, position_ms: 0, at: Date.now() };
      }, 700);
    if (queueSend(m) || roomSend(m)) return;
    const x = room.room!;
    if (m.type === 'enqueue') {
      const it = {
        ...item(0, profiles[0]),
        id: `q${Math.random()}`,
        song: songs.find((s) => s.id === m.song_id)!,
        key: m.key ?? 0,
      };
      if (m.next) x.queue.unshift(it);
      else x.queue.push(it);
    }
    if (m.type === 'dequeue') x.queue = x.queue.filter((y) => y.id !== m.item_id);
    if (m.type === 'play' || m.type === 'pause') x.transport.playing = m.type === 'play';
    if (m.type === 'skip') {
      x.current = x.queue.shift() ?? null;
      x.transport = { ...x.transport, position_ms: 0, at: Date.now() };
    }
  };
  stage.start();
}
