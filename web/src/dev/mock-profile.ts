/**
 * Demo data for the profile page, sign-in, results and rankings. URL options: ?guest, ?out (signed
 * out), ?empty (no records), ?private (not public), ?fail (load fails).
 */
import {
  ApiFail,
  type Auth,
  type Badge,
  type Chart,
  type ErrorCode,
  type LineScore,
  type Me,
  type Note,
  type Performance,
  type Profile,
  type ProfileStats,
  type Rank,
  type ScoreResult,
  type Song,
  type Technique,
  type Tip,
} from '@/lib/api';
import zh from '@/lib/i18n/zh-Hant/profile';

const flag = (k: string) => new URLSearchParams(location.search).has(k),
  DAY = 864e5,
  NONE = Symbol('none');
const fail = (code: ErrorCode, status: number) =>
  new ApiFail({ code, message: 'mock', retryable: false }, status);
const rand = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
/** Same as Rank::from_total in kara-core score.rs. */
export const rankOf = (n: number): Rank =>
  n >= 98
    ? 'sss_plus'
    : n >= 95
      ? 'sss'
      : n >= 92
        ? 'ss'
        : n >= 88
          ? 's'
          : n >= 84
            ? 'aaa'
            : n >= 80
              ? 'aa'
              : n >= 75
                ? 'a'
                : n >= 65
                  ? 'b'
                  : n >= 50
                    ? 'c'
                    : 'd';

const TEXT: Partial<Record<Song['lang'], string[]>> = {
  zh: [
    '月台上的燈還沒有熄',
    '你把外套留在長椅上',
    '最後一班車慢慢開走',
    '我數著窗外的街燈',
    '一盞一盞往後退去',
    '如果當時我多說一句',
    '現在會不會在同一座城市',
    '風從隧道的另一頭吹來',
    '帶著一點海的味道',
    '我們都沒有回頭',
  ],
  ja: [
    'ホームに残る夕焼けの色',
    '君の声がまだ聞こえる',
    '最後の電車が遠ざかる',
    '夏の匂いを連れたまま',
    '何も言えずに手を振った',
    'あの日の空を覚えている',
    '風が少し冷たくなった',
    'もう一度だけ会えたなら',
  ],
  en: [
    'Paper lanterns on the water',
    'Drifting slowly out to sea',
    'Every light a little farther',
    'Every one a memory',
    'Hold the evening for a moment',
    'Let the harbour fall asleep',
    'I will carry what you gave me',
    'It was never mine to keep',
  ],
};
const STEPS = [0, 2, 4, 5, 7, 9, 11, 12],
  charts = new Map<string, Chart>();
/** Generate word timing and notes from the song length and vocal range. */
export function mockChart(s: Song): Chart {
  const old = charts.get(s.id);
  if (old) return old;
  const r = rand(Number(s.id.replace(/\D/g, '')) * 97 + 5),
    text = TEXT[s.lang] ?? TEXT.zh!,
    lines: Chart['lines'] = [],
    notes: Note[] = [],
    beat = 60000 / (s.bpm ?? 100),
    base = Math.round((s.range?.p10 ?? 55) + 1);
  let at = 14000,
    deg = 3;
  while (at < s.duration_ms - 16000) {
    const i = lines.length,
      raw = text[i % text.length],
      words = /[a-z]/i.test(raw) ? raw.split(/(?<= )/) : [...raw],
      start = at,
      part =
        s.parts > 1 && i % 4 === 3
          ? ('all' as const)
          : s.parts > 1 && i % 2
            ? ('b' as const)
            : ('a' as const);
    const tokens = words.map((w, k) => {
      const len = Math.round(beat * (k === words.length - 1 ? 1.8 : r() > 0.75 ? 1 : 0.5)),
        t0 = at;
      at += len;
      deg = Math.min(7, Math.max(0, deg + Math.round((r() - 0.5) * 4)));
      notes.push({
        start_ms: t0,
        end_ms: t0 + len - 30,
        midi: base + STEPS[deg],
        part,
        line: i,
        token: k,
        confidence: 0.92,
      });
      return { text: w, start_ms: t0, end_ms: t0 + len, confidence: 0.92 };
    });
    lines.push({
      id: `l${i}`,
      start_ms: start,
      end_ms: at,
      part,
      background: false,
      tokens,
      translations: {},
      origin: 'user',
      confidence: 0.92,
    });
    at += beat * (i % 8 === 7 ? 10 : 1.5);
  }
  const c: Chart = {
    version: 1,
    song_id: s.id,
    lines,
    notes,
    offset_ms: 0,
    beats_ms: [],
    downbeats_ms: [],
  };
  charts.set(s.id, c);
  return c;
}
const TIPS: Tip[] = [
  'flat',
  'sharp',
  'late_start',
  'early_start',
  'slow_slide',
  'dropped_tail',
  'unstable',
  'short_note',
  'too_quiet',
];
/**
 * Simulate one performance from a total score: the pitch trace of the whole song, per-line results,
 * and techniques.
 */
function sing(s: Song, p: Performance, seed: number): ScoreResult {
  const c = mockChart(s),
    r = rand(seed * 31 + 7),
    sc = p.score!,
    hop = 20,
    trace = new Array<number>(Math.ceil(s.duration_ms / hop)).fill(0),
    octave = seed % 3 === 1 ? -12 : 0,
    lines: LineScore[] = [],
    techniques: ScoreResult['techniques'] = [],
    stop = sc.coverage * s.duration_ms;
  let combo = 0,
    best = 0;
  for (const l of c.lines) {
    if (l.start_ms > stop) break;
    const bad = r(),
      q = Math.min(100, Math.max(0, sc.total + (r() - 0.45) * 26 - (bad > 0.9 ? 42 : 0))),
      judge =
        q >= 90
          ? ('perfect' as const)
          : q >= 75
            ? ('great' as const)
            : q >= 50
              ? ('good' as const)
              : ('miss' as const),
      silent = q < 34,
      tip: Tip = silent ? 'not_sung' : q >= 90 ? 'accurate' : TIPS[Math.floor(r() * TIPS.length)];
    const off = silent
        ? 0
        : tip === 'flat'
          ? -20 - (100 - q) * 1.4
          : tip === 'sharp'
            ? 20 + (100 - q) * 1.4
            : (r() - 0.5) * 20,
      late =
        tip === 'late_start'
          ? 90 + r() * 120
          : tip === 'early_start'
            ? -80 - r() * 90
            : (r() - 0.5) * 40;
    lines.push({ line_id: l.id, score: q, judge, cents_offset: off, timing_ms: late, tip });
    combo = judge === 'miss' ? 0 : combo + 1;
    best = Math.max(best, combo);
    if (silent) continue;
    let prev = 0;
    for (const n of c.notes.filter((x) => c.lines[x.line!] === l)) {
      const len = n.end_ms - n.start_ms,
        vib = len > 700 && r() > 0.4,
        end = tip === 'dropped_tail' || tip === 'short_note' ? n.end_ms - len * 0.4 : n.end_ms;
      if (vib)
        techniques.push({
          kind: 'vibrato',
          start_ms: Math.round(n.start_ms + len * 0.4),
          end_ms: n.end_ms,
        });
      else if (r() > 0.94)
        techniques.push({
          kind: (['scoop', 'fall', 'kobushi', 'hold'] as Technique[])[Math.floor(r() * 4)],
          start_ms: n.start_ms,
          end_ms: n.end_ms,
        });
      for (let t = n.start_ms + late; t < end + late * 0.6; t += hop) {
        const u = (t - n.start_ms - late) / 1000,
          goal = n.midi + p.key + octave + off / 100,
          slide = prev
            ? (prev - goal) * Math.exp(-u * (tip === 'slow_slide' ? 9 : 32))
            : -1.2 * Math.exp(-u * 26),
          wob =
            vib && u > len / 2500
              ? Math.sin(u * 36) * 0.4
              : Math.sin(u * 17 + seed) * (tip === 'unstable' ? 0.42 : 0.09);
        const k = Math.round(t / hop);
        if (k >= 0 && k < trace.length)
          trace[k] = Math.round((goal + slide + wob + (r() - 0.5) * 0.08) * 100);
      }
      prev = n.midi + p.key + octave + off / 100;
    }
  }
  return {
    ...sc,
    rank: rankOf(sc.total),
    lines,
    techniques,
    trace,
    trace_hop_ms: hop,
    max_combo: best,
  };
}
/** A demo recording synthesized from the pitch trace, only for testing the player. */
function tone(trace: number[], hop: number) {
  const sr = 8000,
    n = Math.floor((trace.length * hop * sr) / 1000),
    v = new DataView(new ArrayBuffer(44 + n)),
    str = (o: number, s: string) => [...s].forEach((ch, i) => v.setUint8(o + i, ch.charCodeAt(0)));
  str(0, 'RIFF');
  v.setUint32(4, 36 + n, true);
  str(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, sr, true);
  v.setUint32(28, sr, true);
  v.setUint16(32, 1, true);
  v.setUint16(34, 8, true);
  str(36, 'data');
  v.setUint32(40, n, true);
  let ph = 0,
    amp = 0;
  for (let i = 0; i < n; i++) {
    const c = trace[Math.floor((i * 1000) / sr / hop)];
    amp += ((c ? 1 : 0) - amp) * 0.004;
    if (c) ph += (2 * Math.PI * 440 * 2 ** ((c / 100 - 69) / 12)) / sr;
    v.setUint8(44 + i, 128 + Math.sin(ph) * 40 * amp);
  }
  return URL.createObjectURL(new Blob([v], { type: 'audio/wav' }));
}
const EARNED: Record<string, number> = {
  first_song: 200,
  songs_10: 180,
  songs_50: 120,
  songs_200: 6,
  unique_25: 150,
  hours_10: 90,
  score_90: 110,
  score_95: 34,
  pitch_95: 60,
  all_85: 20,
  no_miss: 45,
  combo_50: 44,
  languages_3: 170,
  duet_1: 160,
  streak_7: 80,
  repeat_10: 70,
  improve_10: 30,
  import_10: 100,
};
const PART: Record<string, number> = {
  songs_1000: 0.214,
  unique_100: 0.96,
  hours_50: 0.964,
  score_98: 0.994,
  stability_95: 0.93,
  expression_90: 0.97,
  rhythm_95: 0.99,
  vibrato_20: 0.7,
  hard_85: 0.82,
  level_8: 0.9,
  languages_5: 0.6,
  range_24: 0.999,
  duet_20: 0.35,
  streak_30: 0.23,
  day_20: 0.55,
};

type World = {
  songs: Song[];
  profiles: Profile[];
  performances: Performance[];
  me: Me;
  stats: ProfileStats;
};
export { NONE as UNHANDLED };
export function profileMock({ songs, profiles, performances, me, stats }: World) {
  const now = Date.now();
  let signed = !flag('out');
  Object.assign(profiles[0], {
    title: 'combo_50',
    bio: '平日晚上多半在客廳練唱。最近在練長音。',
    card: {
      ...profiles[0].card,
      pattern: 'grooves',
      badges: ['score_95', 'streak_7', 'languages_3'],
      favorite_song: 'song1',
    },
  } satisfies Partial<Profile>);
  Object.assign(profiles[1].card, { pattern: 'facets' });
  Object.assign(profiles[2], { title: 'songs_200' });
  Object.assign(profiles[2].card, { pattern: 'beams', badges: ['songs_200', 'duet_20'] });
  const extra = (
    [
      ['p5', '林曉東與小島樂團合唱並由許多朋友協力', '#ff8a7a', 'tiles'],
      ['p6', 'Alexandria Montgomery-W', '#d3c4ff', 'discs'],
      ['p7', '한서윤', '#b8e0c8', 'scales'],
      ['p8', '陳以安', '#c9ccd4', 'notes'],
    ] as const
  ).map(([id, name, color, pattern], i): Profile => ({
    id,
    name,
    role: 'member',
    bio: '',
    card: { layout: 'banner', color, pattern, badges: [] },
    has_pin: i === 1,
    pending: flag('pending') && i === 2,
    level: 3 + i * 4,
    created_at: now - 9e9,
    last_seen_at: now - i * DAY * 5,
  }));
  const all = [...profiles, ...extra];
  // ?pending: someone is waiting for approval; ?waiting: you are waiting for approval; ?outside: a
  // guest has to enter the room code (the correct one is 482715)
  if (flag('pending')) {
    all.find((x) => x.pending)!.role = 'guest';
    profiles.push(all.find((x) => x.pending)!);
  }
  if (flag('waiting')) me.profile = { ...profiles[1], role: 'guest', pending: true };
  if (flag('guest')) me.profile = { ...profiles[3], name: '訪客' };
  // Several results for the same song and other people's results, for comparison and ranking.
  const add = (
    id: string,
    song: Song,
    who: string,
    total: number,
    days: number,
    o: Partial<Performance> = {},
    coverage = 1,
  ) => {
    if (!performances.some((p) => p.id === id))
      performances.push({
        id,
        song_id: song.id,
        song_title: song.title,
        song_artist: song.artist,
        profile_id: who,
        part: 'a',
        key: -2,
        rate: 1,
        partners: [],
        personal_best: false,
        sung_at: now - days * DAY,
        ...o,
        score: {
          total,
          rank: rankOf(total),
          bonus: 1.4,
          breakdown: {
            pitch: Math.min(100, total + 2),
            stability: total - 6,
            expression: total - 3,
            rhythm: Math.min(100, total + 1),
            long_tone: total - 8,
            technique: 58,
          },
          max_combo: 24,
          coverage,
          difficulty: 'normal',
          trace_hop_ms: 20,
          trace: [],
          techniques: [],
          lines: [],
        },
      });
  };
  [72.4, 79.1, 77.8, 84.6, 88.3, 91.27].forEach((t, i) =>
    add(`best${i}`, songs[0], 'p1', t, 60 - i * 11, {
      personal_best: i !== 2,
      recording: i === 5 ? 'mock' : null,
    }),
  );
  add('half', songs[2], 'p1', 74.2, 3, { partners: ['p3'] }, 0.4);
  [
    ['p2', 94.62, 40],
    ['p3', 96.8, 2],
    ['p5', 90.05, 9],
    ['p6', 82.4, 70],
    ['p7', 88.9, 1],
    ['p8', 63.2, 4],
    ['p2', 89.4, 3],
    ['p3', 91, 50],
  ].forEach(([w, t, d], i) => add(`rank${i}`, songs[0], w as string, t as number, d as number));
  if (!performances.some((p) => p.id === 'noscore'))
    performances.push({
      id: 'noscore',
      song_id: 'song12',
      song_title: songs[12].title,
      song_artist: songs[12].artist,
      profile_id: 'p1',
      part: 'a',
      key: 0,
      rate: 1,
      partners: [],
      personal_best: false,
      sung_at: now - 5 * DAY,
      score: null,
    });
  if (!performances.some((p) => p.id === 'simple'))
    performances.push({
      ...performances.find((p) => p.id === 'noscore')!,
      id: 'simple',
      song_id: 'simple1',
      song_title: '港口晚風',
      song_artist: '夜行電台',
      sung_at: now - 6 * DAY,
    });
  const badges = (id: string): Badge[] =>
    Object.entries(zh.badge).map(([b, x]) => {
      const d = id === 'p1' ? EARNED[b] : (b.length + id.charCodeAt(1)) % 3 ? undefined : 40;
      return {
        id: b,
        name: x.name,
        description: x.desc,
        earned_at: d === undefined ? null : now - d * DAY,
        progress: d === undefined ? (PART[b] ?? 0) : 1,
      };
    });
  const auth = (): Auth => ({ token: 'mock', me }),
    image = (b: unknown) => (b instanceof Blob ? URL.createObjectURL(b) : null);

  return async (method: string, p: string, q: URLSearchParams, body: unknown): Promise<unknown> => {
    const id = p.split('/')[2],
      b = (body ?? {}) as Record<string, string | undefined>;
    if (flag('fail') && /^\/(profiles|performances|songs\/[^/]+\/leaderboard)/.test(p))
      throw fail('offline', 0);
    if (p === '/songs/simple1')
      return { ...songs[4], id: 'simple1', title: '港口晚風', artist: '夜行電台', mode: 'simple' };
    if (p === '/auth/login') {
      const x = all.find((y) => y.id === b.profile_id);
      if (!x) throw fail('not_found', 404);
      if (x.has_pin && b.pin !== '1234') throw fail('unauthorized', 401);
      me.profile = x;
      signed = true;
      return auth();
    }
    if (p === '/auth/guest' && method === 'GET') return { name: '訪客 1' };
    if (p === '/auth/guest') {
      me.profile = { ...profiles[3], id: 'g1', name: b.name ?? '訪客 1', has_pin: false };
      all.push(me.profile);
      signed = true;
      return auth();
    }
    if (p === '/auth/logout') {
      signed = false;
      return undefined;
    }
    if (p === '/profiles' && method === 'POST') {
      if (all.some((x) => x.name === b.name && x.role !== 'guest')) throw fail('conflict', 409);
      const x: Profile = {
        ...profiles[1],
        id: `n${all.length}`,
        name: b.name!,
        role: 'member',
        has_pin: !!b.pin,
        level: 1,
        title: null,
        card: { layout: 'banner', color: '#a8dfe8', pattern: 'plain', badges: [] },
      };
      all.push(x);
      me.profile = x;
      signed = true;
      return auth();
    }
    if (p === '/profiles') return all.filter((x) => x.role !== 'guest' || x.pending);
    if (p.startsWith('/me') && !signed) throw fail('unauthorized', 401);
    if (p === '/me' && method === 'PATCH') {
      const x = body as {
        profile?: Partial<Profile>;
        singer?: object;
        ui?: object;
        pin?: string | null;
      };
      if (x.profile)
        Object.assign(me.profile, x.profile, { card: { ...me.profile.card, ...x.profile.card } });
      if (x.singer) Object.assign(me.singer, x.singer);
      if (x.ui) Object.assign(me.ui, x.ui);
      if (x.pin !== undefined) me.profile.has_pin = !!x.pin;
      return structuredClone(me);
    }
    if (p === '/me/avatar' || p === '/me/banner') {
      me.profile[p === '/me/avatar' ? 'avatar' : 'banner'] =
        method === 'DELETE' ? null : image(body);
      return structuredClone(me.profile);
    }
    if (/^\/profiles\/[^/]+$/.test(p)) {
      const x = all.find((y) => y.id === id);
      if (!x) throw fail('not_found', 404);
      if (method === 'PATCH' && b.name) {
        if (all.some((y) => y.name === b.name && y.id !== id)) throw fail('conflict', 409);
        x.name = b.name;
        return { ...x };
      }
      if (method === 'PATCH' && 'queue_limit' in b) {
        if (flag('sysfail2')) throw fail('offline', 0);
        Object.assign(x, { queue_limit: (b as { queue_limit?: number | null }).queue_limit });
        return { ...x };
      }
      return x;
    }
    if (/^\/profiles\/[^/]+\/./.test(p) && flag('private') && id !== me.profile.id)
      throw fail('forbidden', 403);
    if (p.endsWith('/badges'))
      return flag('empty')
        ? badges(id).map((x) => ({ ...x, earned_at: null, progress: 0 }))
        : badges(id);
    if (p.endsWith('/stats'))
      return flag('empty') || flag('guest')
        ? {
            songs_sung: 0,
            unique_songs: 0,
            sing_time_ms: 0,
            xp: 0,
            xp_next_level: 100,
            streak_days: 0,
            top_artists: [],
            weekly: Array(12).fill(0),
          }
        : id === 'p1'
          ? { ...stats, xp: 412, xp_next_level: 650 }
          : { ...stats, songs_sung: 88, range: { low: 52, high: 79, p10: 57, p90: 72 } };
    if (/^\/profiles\/[^/]+\/performances$/.test(p))
      return flag('empty')
        ? []
        : performances.filter((x) => x.profile_id === id).sort((x, y) => y.sung_at - x.sung_at);
    if (p.endsWith('/leaderboard')) {
      const m = new Map<string, Performance>();
      if (!flag('empty'))
        for (const x of performances)
          if (
            x.song_id === id &&
            x.score &&
            x.score.coverage >= 0.3 &&
            x.profile_id &&
            x.score.total > (m.get(x.profile_id)?.score?.total ?? 0)
          )
            m.set(x.profile_id, x);
      return [...m.values()].sort((a, c) => c.score!.total - a.score!.total);
    }
    if (method === 'DELETE' && /^\/performances\/[^/]+(\/recording)?$/.test(p)) {
      const i = performances.findIndex((x) => x.id === id);
      if (i < 0) throw fail('not_found', 404);
      if (p.endsWith('/recording')) performances[i].recording = null;
      else performances.splice(i, 1);
      return undefined;
    }
    if (/^\/performances\/[^/]+$/.test(p)) {
      const i = performances.findIndex((x) => x.id === id),
        x = performances[i],
        s = songs.find((y) => y.id === x?.song_id);
      if (!x) throw fail('not_found', 404);
      if (!x.score || !s) return x;
      const score = sing(s, x, i + 1);
      return { ...x, score, recording: x.recording ? tone(score.trace, 20) : null };
    }
    if (/^\/songs\/[^/]+$/.test(p) && method === 'GET' && !songs.some((s) => s.id === id))
      throw fail('not_found', 404);
    void q;
    return NONE;
  };
}
