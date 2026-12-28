/**
 * Demo data for the song info page and the editor: chart, pitch, conflicts, lyric candidates, and
 * audio tracks synthesized in code. All lyrics are original.
 * Open `/songs/demo/edit` (Mandarin, singing together), `demo-ja` (furigana and romaji) or
 * `demo-dense` (6 minutes, 1500 notes) directly; other songs use the shared demo chart.
 * Simple mode: `demo-simple` (line timing), `demo-plain` (text only), `demo-once` (one-time
 * request).
 * URL parameters: ?clash (someone else updated it before the save), ?noaudio, ?nochart, ?fail (load
 * fails), ?deny (save is rejected).
 */
import {
  ApiFail,
  type Chart,
  type F0Track,
  type ImportJob,
  type Line,
  type ConfirmRequest,
  type LyricConflict,
  type LyricSearch,
  type ReviewLyrics,
  type MockIo,
  type Note,
  type Song,
} from '@/lib/api';
import { reviewOf, searchLyrics } from './mock-confirm';
import { fingerprint } from '@/pages/song/editor/draft';
import { tokenize } from '@/pages/song/editor/tokenize';

type World = { songs: Song[]; unhandled: symbol; chartOf: (s: Song) => Chart };
type Pack = {
  song: Song;
  chart: Chart;
  conflicts: LyricConflict[];
  f0?: F0Track;
  urls?: Record<string, string>;
  edited?: boolean;
  fixed?: Partial<ReviewLyrics>;
  /** The content before the last "wrong lyrics" change was applied */
  before?: Pick<Pack, 'song' | 'chart' | 'conflicts' | 'edited' | 'fixed'>;
};
const flag = (k: string) => new URLSearchParams(location.search).has(k);
const rand = (seed: number) => () => {
  seed = (seed * 48271) % 2147483647;
  return seed / 2147483647;
};
const ZH = [
  '站前的鐘停在九點四十',
  '我把車票折成一半',
  '你說下一班就回來',
  '街燈一盞一盞亮起',
  '雨還沒有決定要不要下',
  '如果列車晚一點開',
  '我們就多說一句話',
  '讓末班車慢慢走',
  '讓城市替我們保留',
  '這一段沒有說完的路',
  '你站在月台那一頭',
  '我揮手你沒有看見',
  '後來我也學會等待',
  '等一盞燈等一個人',
  '等雨停了再出發',
];
const JA: [string, string][] = [
  ['駅|えき|eki,の||no,時|と|to,計|けい|kei,が||ga,止|と|to,ま||ma,る||ru', '車站的時鐘停了'],
  ['君|きみ|kimi,の||no,声|こえ|koe,を||o,探|さが|saga,し||shi,た||ta', '我尋找你的聲音'],
  [
    '夏|なつ|natsu,の||no,風|かぜ|kaze,が||ga,通|とお|too,り||ri,過|す|su,ぎ||gi,て||te',
    '夏天的風吹過',
  ],
  ['手|て|te,を||o,振|ふ|fu,る||ru,影|かげ|kage,が||ga,伸|の|no,び||bi,る||ru', '揮手的影子拉長了'],
];
const SCALE = [0, 2, 4, 7, 9, 12, 14, 16];

/** Generate word timing and notes from the beat, and plant a few things that need fixing. */
function compose(o: {
  id: string;
  sec: number;
  bpm: number;
  base: number;
  lines: { text: string[]; ruby?: (string | null)[]; roman?: string[]; tr?: string }[];
  unit: number;
  duet?: boolean;
  seed: number;
}): { chart: Chart; clean: Note[] } {
  const r = rand(o.seed),
    beat = 60000 / o.bpm,
    beats = Array.from({ length: Math.floor((o.sec * 1000) / beat) }, (_, i) =>
      Math.round(i * beat),
    ),
    lines: Line[] = [],
    notes: Note[] = [];
  let at = beat * 8,
    deg = 3,
    n = 0;
  while (at < o.sec * 1000 - beat * 8) {
    const src = o.lines[n % o.lines.length],
      start = Math.round(at),
      i = lines.length,
      part = !o.duet
        ? ('a' as const)
        : n % 6 === 5
          ? ('all' as const)
          : n % 6 > 2
            ? ('b' as const)
            : ('a' as const);
    const tokens = src.text.map((text, k) => {
      const last = k === src.text.length - 1,
        len = beat * o.unit * (last ? 3 : r() > 0.8 ? 2 : 1),
        a = Math.round(at),
        b = Math.round(at + len);
      at += len;
      deg = Math.min(7, Math.max(0, deg + Math.round((r() - 0.5) * 4)));
      if (b < o.sec * 1000)
        notes.push({
          start_ms: a + 10,
          end_ms: b - 15,
          midi: o.base + SCALE[deg],
          part,
          line: i,
          token: k,
          confidence: r() > 0.94 ? 0.45 : 0.9,
        });
      return {
        text,
        start_ms: a,
        end_ms: b,
        ruby: src.ruby?.[k] ?? null,
        roman: src.roman?.[k] ?? null,
        confidence: r() > 0.96 ? 0.4 : 0.93,
      };
    });
    lines.push({
      id: `l${i}`,
      start_ms: start,
      end_ms: Math.round(at),
      part,
      background: false,
      tokens,
      translations: src.tr ? { 'zh-Hant': src.tr } : {},
      origin: 'lrclib',
      confidence: 0.92,
    });
    if (o.duet && n % 5 === 4) {
      const b0 = Math.round(at - beat * 0.5);
      lines.push({
        id: `l${i}b`,
        start_ms: b0,
        end_ms: b0 + Math.round(beat * 1.6),
        part: 'b',
        background: true,
        tokens: [
          {
            text: '啊',
            start_ms: b0,
            end_ms: b0 + Math.round(beat * 1.6),
            ruby: null,
            roman: null,
            confidence: 0.8,
          },
        ],
        translations: {},
        origin: 'model',
        confidence: 0.7,
      });
    }
    n++;
    at = Math.ceil((at + beat * (n % 4 ? 1 : 6)) / beat) * beat;
  }
  lines.sort((a, b) => a.start_ms - b.start_ms);
  const map = new Map(lines.map((l, i) => [l.id, i]));
  for (const x of notes) x.line = map.get(`l${x.line}`)!;
  const clean = notes.map((x) => ({ ...x }));
  notes.forEach((x, i) => {
    if (i % 41 === 20) x.midi += 12;
    else if (i % 53 === 30) x.midi -= 12;
    else x.midi = Math.round((x.midi + (r() - 0.5) * 0.3) * 100) / 100;
    if (i % 37 === 9) x.token = null;
  });
  return {
    clean,
    chart: {
      version: 1,
      song_id: o.id,
      lines,
      notes,
      offset_ms: 0,
      beats_ms: beats,
      downbeats_ms: beats.filter((_, i) => i % 4 === 0),
    },
  };
}
/** The original singer's pitch: scoops, vibrato, and slight inaccuracy. */
function voice(notes: readonly Note[], ms: number, seed: number): F0Track {
  const hop = 10,
    n = Math.ceil(ms / hop),
    cents = new Array<number>(n).fill(0),
    rms = new Array<number>(n).fill(-60),
    r = rand(seed);
  let prev = 0,
    end = 0;
  for (const x of [...notes].sort((a, b) => a.start_ms - b.start_ms)) {
    const len = x.end_ms - x.start_ms,
      tune = (r() - 0.5) * 0.35,
      from = x.start_ms - end < 200 && prev ? prev : x.midi - 1.5;
    for (let k = Math.ceil(x.start_ms / hop); k * hop < x.end_ms && k < n; k++) {
      const u = (k * hop - x.start_ms) / 1000,
        vib = len > 500 && u > 0.25 ? Math.sin(u * 36) * 0.35 : 0;
      cents[k] = Math.round((x.midi + tune + (from - x.midi) * Math.exp(-u * 28) + vib) * 100);
      rms[k] = Math.round(
        -12 - 14 * Math.exp(-u * 40) - 10 * Math.max(0, u - len / 1000 + 0.08) * 10,
      );
    }
    prev = x.midi;
    end = x.end_ms;
  }
  return { hop_ms: hop, cents, rms_db: rms };
}
const SR = 11025;
function wav(data: Int16Array): string {
  const v = new DataView(new ArrayBuffer(44)),
    s = (o: number, t: string) => [...t].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  s(0, 'RIFF');
  v.setUint32(4, 36 + data.byteLength, true);
  s(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, SR, true);
  v.setUint32(28, SR * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  s(36, 'data');
  v.setUint32(40, data.byteLength, true);
  return URL.createObjectURL(new Blob([v, data as Int16Array<ArrayBuffer>], { type: 'audio/wav' }));
}
/** Synthesize the lead vocals (harmonics) and the backing track (chords, bass, drum hits). */
function render(
  f0: F0Track,
  beats: readonly number[],
  base: number,
  ms: number,
): Record<string, string> {
  const n = Math.floor((ms * SR) / 1000),
    lead = new Int16Array(n),
    inst = new Int16Array(n),
    mix = new Int16Array(n),
    chords = [
      [0, 4, 7],
      [9, 12, 16],
      [5, 9, 12],
      [7, 11, 14],
    ].map((c) => c.map((x) => (2 * Math.PI * 440 * 2 ** ((base - 12 + x - 69) / 12)) / SR));
  let ph = 0,
    amp = 0,
    b = 0,
    seed = 1;
  for (let i = 0; i < n; i++) {
    const t = (i * 1000) / SR,
      c = f0.cents[Math.floor(t / f0.hop_ms)] ?? 0,
      level = c ? 10 ** ((f0.rms_db[Math.floor(t / f0.hop_ms)] + 4) / 20) : 0;
    amp += (level - amp) * 0.01;
    if (c) ph += (2 * Math.PI * 440 * 2 ** ((c / 100 - 69) / 12)) / SR;
    const v =
      amp *
      (Math.sin(ph) + 0.5 * Math.sin(2 * ph) + 0.3 * Math.sin(3 * ph) + 0.15 * Math.sin(4 * ph)) *
      0.4;
    while (b + 1 < beats.length && beats[b + 1] <= t) b++;
    const u = (t - (beats[b] ?? 0)) / 1000,
      ch = chords[(b >> 2) % 4];
    seed = (seed * 16807) % 2147483647;
    const pad =
        (Math.sin(ch[0] * i) + Math.sin(ch[1] * i) + Math.sin(ch[2] * i)) *
        0.07 *
        (0.6 + 0.4 * Math.exp(-u * 3)),
      kick =
        Math.sin(2 * Math.PI * (48 * u + 7 * (1 - Math.exp(-u * 40)))) *
        Math.exp(-u * 13) *
        (b % 2 ? 0.12 : 0.5),
      snare = b % 2 ? (seed / 1073741824 - 1) * Math.exp(-u * 24) * 0.2 : 0,
      a = pad + kick + snare;
    lead[i] = Math.max(-1, Math.min(1, v)) * 30000;
    inst[i] = Math.max(-1, Math.min(1, a)) * 30000;
    mix[i] = Math.max(-1, Math.min(1, v * 0.8 + a * 0.8)) * 30000;
  }
  return { original: wav(mix), lead: wav(lead), instrumental: wav(inst) };
}

export function editorMock(w: World) {
  const packs = new Map<string, Pack>(),
    jobs = new Map<string, { job: ImportJob; at: number; id: string; text?: string }>();
  let clashed = false;
  const base = (
    id: string,
    title: string,
    artist: string,
    from: number,
    o: Partial<Song>,
  ): Song => ({ ...w.songs[from], id, title, artist, album: null, tags: [], ...o });
  const demo = (id: string): Pack | null => {
    if (id === 'demo') {
      const { chart, clean } = compose({
          id,
          sec: 238,
          bpm: 92,
          base: 55,
          unit: 0.5,
          duet: true,
          seed: 11,
          lines: ZH.map((x) => ({
            text: tokenize(x),
            tr: x === ZH[0] ? 'The station clock has stopped at 9:40' : undefined,
          })),
        }),
        at = (k: number) => chart.lines.filter((l) => !l.background)[k],
        text = (l: Line) => l.tokens.map((t) => t.text).join('');
      const c = (
        k: number,
        i: number,
        m: number,
        heard: string,
        confidence: number,
      ): LyricConflict => {
        const l = at(k),
          T = l.tokens.slice(i, i + m);
        return {
          id: `c${k}`,
          line_id: l.id,
          start_ms: T[0].start_ms,
          end_ms: T.at(-1)!.end_ms,
          source_text: T.map((t) => t.text).join(''),
          heard_text: heard,
          use_heard: false,
          confidence,
          resolved: false,
        };
      };
      const conflicts = [
        c(1, 2, 2, '車標', 0.44),
        c(4, 4, 2, '覺定', 0.62),
        c(6, 4, 1, '講', 0.91),
        {
          ...c(9, 0, 1, '', 0.55),
          source_text: text(at(9)),
          start_ms: at(9).start_ms,
          end_ms: at(9).end_ms,
        },
      ];
      const sections = [
        ['intro', 0, 5200],
        ['verse', 5200, 46000],
        ['pre_chorus', 46000, 60000],
        ['chorus', 60000, 92000],
        ['verse', 92000, 130000],
        ['chorus', 130000, 164000],
        ['solo', 164000, 182000],
        ['chorus', 182000, 222000],
        ['outro', 222000, 238000],
      ].map(([kind, a, b]) => ({ kind, start_ms: a, end_ms: b }) as Song['sections'][number]);
      return {
        chart,
        conflicts,
        f0: voice(clean, 238000, 5),
        song: base(id, '末班車之前', '林曉東', 0, {
          bpm: 92,
          sections,
          parts: 2,
          musical_key: 'G',
          album: '夜間時刻表',
          tags: ['對唱', '慢歌'],
          range: { low: 53, high: 71, p10: 55, p90: 67 },
          quality: {
            lyrics: 0.86,
            timing: 0.93,
            melody: 0.74,
            origin: 'lrclib',
            needs_review: true,
            conflicts: 4,
          },
          source: {
            platform: 'youtube',
            url: 'https://www.youtube.com/watch?v=demo',
            uploader: '示範資料',
          },
        }),
      };
    }
    if (id === 'demo-ja') {
      const lines = JA.map(([s, tr]) => {
          const p = s.split(',').map((x) => x.split('|'));
          return {
            text: p.map((x) => x[0]),
            ruby: p.map((x) => x[1] || null),
            roman: p.map((x) => x[2]),
            tr,
          };
        }),
        { chart, clean } = compose({ id, sec: 180, bpm: 128, base: 60, unit: 1, seed: 21, lines });
      return {
        chart,
        conflicts: [],
        f0: voice(clean, 180000, 9),
        song: base(id, '夏の終わりの駅', '青木ミナ', 1, {
          duration_ms: 180000,
          bpm: 128,
          tags: ['動畫'],
          quality: {
            lyrics: 0.97,
            timing: 0.91,
            melody: 0.9,
            origin: 'amll',
            needs_review: false,
            conflicts: 0,
          },
        }),
      };
    }
    if (id === 'demo-dense') {
      const { chart, clean } = compose({
        id,
        sec: 360,
        bpm: 168,
        base: 57,
        unit: 0.5,
        seed: 33,
        lines: Array.from({ length: 12 }, (_, i) => ({
          text: tokenize(
            ZH[i % ZH.length] + ZH[(i * 5 + 3) % ZH.length] + ZH[(i * 7 + 1) % ZH.length],
          ),
        })),
      });
      return {
        chart,
        conflicts: [],
        f0: voice(clean, 360000, 13),
        song: base(id, '一百零八層', '林曉東與小島樂團合唱並由許多朋友協力演出', 14, {
          duration_ms: 360000,
          bpm: 168,
        }),
      };
    }
    if (['demo-simple', 'demo-plain', 'demo-once'].includes(id)) {
      const p = demo('demo')!,
        lines = p.chart.lines
          .filter((l) => !l.background)
          .map((l) => ({ ...l, part: 'a' as const })),
        plain = id === 'demo-plain';
      const chart: Chart = {
        ...p.chart,
        song_id: id,
        notes: [],
        beats_ms: [],
        lines: plain
          ? lines.slice(0, 15).map((l) => ({
              ...l,
              start_ms: 0,
              end_ms: 0,
              tokens: l.tokens.map((t) => ({ ...t, start_ms: 0, end_ms: 0 })),
            }))
          : lines,
      };
      return {
        ...p,
        chart,
        conflicts: [],
        song: {
          ...p.song,
          id,
          title: id === 'demo-once' ? '港口晚風' : plain ? '海邊的電話亭' : '末班車之前',
          artist: p.song.artist,
          parts: 1,
          sections: [],
          mode: 'simple',
          temporary: id === 'demo-once',
          range: null,
          difficulty: null,
          quality: { ...p.song.quality, conflicts: 0, needs_review: false },
          readiness: { ...p.song.readiness, stems: false, melody: false, timing: !plain },
          video: { path: 'video.mp4', mime: 'video/mp4', bytes: 48e6, gain_db: 0 },
        },
      };
    }
    return null;
  };
  const pack = (id: string): Pack | null => {
    const old = packs.get(id);
    if (old) return old;
    const s = w.songs.find((x) => x.id === id);
    let p = demo(id);
    if (!p && s) {
      const c = structuredClone(w.chartOf(s)),
        beat = 60000 / (s.bpm ?? 100);
      if (c.beats_ms.length < 2)
        c.beats_ms = Array.from({ length: Math.floor(s.duration_ms / beat) }, (_, i) =>
          Math.round((14000 % beat) + i * beat),
        );
      p = {
        song: s,
        chart: c,
        conflicts: Array.from({ length: s.quality.conflicts }, (_, k) => {
          const l = c.lines[k * 3 + 1],
            t = l.tokens[2];
          return {
            id: `c${k}`,
            line_id: l.id,
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            source_text: t.text,
            heard_text: ['燈', '走', '裡'][k % 3],
            use_heard: false,
            confidence: 0.4 + k * 0.25,
            resolved: false,
          };
        }),
      };
    }
    if (p) {
      p.edited = flag('edited');
      if (flag('duet')) p.song = { ...p.song, duet_model: 'bs-roformer-duet-sucial' };
      if (flag('listed'))
        p.song = { ...p.song, quality: { ...p.song.quality, needs_review: true } };
      packs.set(id, p);
    }
    return p;
  };
  const f0 = (p: Pack) => (p.f0 ??= voice(p.chart.notes, p.song.duration_ms, 3));
  const publicSong = (p: Pack): Song => {
    p.urls ??= flag('noaudio') ? {} : render(f0(p), p.chart.beats_ms, 55, p.song.duration_ms);
    return {
      ...p.song,
      stems: Object.fromEntries(
        Object.entries(p.urls)
          .filter(([k]) => k === 'original' || p.song.mode !== 'simple')
          .map(([k, path]) => [
            k,
            { path, mime: 'audio/wav', bytes: p.song.duration_ms * 90, gain_db: 0 },
          ]),
      ),
      readiness: { ...p.song.readiness, lyrics: p.chart.lines.length > 0 },
    };
  };
  const makeJob = (id: string, p: Pack, text?: string): ImportJob => {
    const job: ImportJob = {
      id: `ed${jobs.size}`,
      song_id: id,
      title: p.song.title,
      artist: p.song.artist,
      state: 'running',
      mode: p.song.mode,
      temporary: p.song.temporary,
      for_room: false,
      progress: 0.05,
      notes: [],
      stages: [],
      created_at: Date.now(),
    };
    jobs.set(job.id, { job, at: Date.now(), id, text });
    return job;
  };
  /** Handles only editor paths; everything else returns `unhandled`. */
  return async (method: string, path: string, body: unknown, io: MockIo): Promise<unknown> => {
    const m = /^\/songs\/([^/]+)(\/.*)?$/.exec(path),
      mine = location.pathname.startsWith('/songs/');
    if (path === '/imports' && mine && method === 'GET')
      return [...jobs.values()].filter((x) => x.job.state === 'running').map((x) => x.job);
    if (/^\/imports\/ed\d+$/.test(path)) {
      const x = jobs.get(path.split('/')[2]);
      if (!x) throw new ApiFail({ code: 'not_found', message: 'mock', retryable: false }, 404);
      const k = (Date.now() - x.at) / 5000;
      if (k >= 1 && x.job.state === 'running') {
        x.job = { ...x.job, state: 'done', progress: 1 };
        if (x.text) {
          const p = pack(x.id)!,
            T = x.text
              .split('\n')
              .map((l) => l.replace(/\[[^\]]*\]|<[^>]*>/g, '').trim())
              .filter(Boolean);
          let at = 6000;
          p.chart = {
            ...p.chart,
            version: 1,
            notes: p.chart.notes.map((n) => ({ ...n, line: null, token: null })),
            lines: T.map((l, i) => {
              const s = at,
                tk = tokenize(l).map((text) => {
                  const a = at;
                  at += 320;
                  return { text, start_ms: a, end_ms: at, confidence: 0.9 };
                });
              const e = at;
              at += 900;
              return {
                id: `n${i}`,
                start_ms: s,
                end_ms: e,
                part: 'a' as const,
                background: false,
                tokens: tk,
                translations: {},
                origin: 'user' as const,
                confidence: 0.9,
              };
            }),
          };
          p.conflicts = [];
        }
      } else if (k < 1) x.job = { ...x.job, progress: k };
      return x.job;
    }
    if (!m || (!mine && !/^\/(review|fix|lyrics\/search)/.test(m[2] ?? ''))) return w.unhandled;
    const id = decodeURIComponent(m[1]),
      sub = m[2] ?? '';
    if (flag('fail')) throw new ApiFail({ code: 'offline', message: 'mock', retryable: true }, 0);
    const p = pack(id);
    if (!p) {
      if (!sub) throw new ApiFail({ code: 'not_found', message: 'mock', retryable: false }, 404);
      return w.unhandled;
    }
    if (!sub) {
      if (method === 'DELETE') {
        const i = w.songs.findIndex((s) => s.id === id);
        if (i >= 0) w.songs.splice(i, 1);
        packs.delete(id);
        return undefined;
      }
      if (method === 'PATCH') {
        p.song = { ...p.song, ...(body as Partial<Song>) };
        const s = w.songs.find((x) => x.id === id);
        if (s) Object.assign(s, body);
      }
      return publicSong(p);
    }
    // Same as the server: nothing is written if the version does not match. `?clash` simulates
    // someone else having just saved a new version.
    const other = () => {
        clashed = true;
        p.chart = {
          ...p.chart,
          lines: p.chart.lines.map((l, i) =>
            i === 2 ? { ...l, translations: { 'zh-Hant': '別人加上的翻譯' } } : l,
          ),
        };
      },
      tag = () => `"${fingerprint(p.chart)}"`;
    if (io.tag !== null && (method === 'PUT' || method === 'POST') && io.tag !== tag())
      throw new ApiFail({ code: 'conflict', message: 'mock', retryable: false }, 409);
    if (sub === '/chart') {
      if (flag('nochart') && !jobs.size)
        throw new ApiFail({ code: 'not_found', message: 'mock', retryable: false }, 404);
      if (method === 'PUT') {
        if (flag('deny'))
          throw new ApiFail({ code: 'forbidden', message: 'mock', retryable: false }, 403);
        p.edited = true;
        p.chart = structuredClone(body as Chart);
        io.tag = tag();
        return structuredClone(p.chart);
      }
      if (flag('clash') && packs.has(id) && localStorage.getItem(`kara_draft:${id}`) && !clashed)
        other();
      io.tag = tag();
      return structuredClone(p.chart);
    }
    if (sub === '/f0') return f0(p);
    if (sub === '/conflicts') return structuredClone(p.conflicts);
    if (sub.startsWith('/conflicts/')) {
      const c = p.conflicts.find((x) => x.id === sub.split('/')[2]);
      if (c) {
        c.use_heard = (body as { use_heard: boolean }).use_heard;
        c.resolved = true;
      }
      p.song = {
        ...p.song,
        quality: { ...p.song.quality, conflicts: p.conflicts.filter((x) => !x.resolved).length },
      };
      io.tag = tag();
      return p.conflicts;
    }
    // "Wrong lyrics". `?edited`: edited by hand; `?listed`: listed for review; `?noname`: no artist
    // and no lyrics.
    if (sub === '/review') {
      const v = reviewOf(p.song, 0);
      v.doubts = [];
      v.lang = p.song.lang;
      if (flag('noname')) {
        v.artist = '';
        v.lyrics = null;
        v.others = [];
      } else if (p.fixed) Object.assign(v.lyrics!, p.fixed);
      return {
        review: v,
        edited: !!p.edited,
        can_undo: !!p.before,
        job_id:
          [...jobs.values()].find((x) => x.id === id && x.job.state === 'running')?.job.id ?? null,
      };
    }
    if (sub === '/lyrics/search') return searchLyrics(null, p.song, body as LyricSearch);
    if (sub === '/fix') {
      const b = body as ConfirmRequest,
        words = !!(b.lyrics || b.candidate || b.lang);
      await new Promise((r) => setTimeout(r, 400));
      if (p.edited && words && !b.discard_edits)
        throw new ApiFail({ code: 'conflict', message: 'mock', retryable: false }, 409);
      p.before = structuredClone({
        song: p.song,
        chart: p.chart,
        conflicts: p.conflicts,
        edited: p.edited,
        fixed: p.fixed,
      });
      const next = {
        title: b.title ?? p.song.title,
        artist: b.artist ?? p.song.artist,
        lang: b.lang ?? p.song.lang,
        quality: { ...p.song.quality, needs_review: false },
      };
      p.song = { ...p.song, ...next };
      Object.assign(w.songs.find((x) => x.id === id) ?? {}, next);
      if (b.hide_lyrics != null) {
        p.song = { ...p.song, hide_lyrics: b.hide_lyrics };
        Object.assign(w.songs.find((x) => x.id === id) ?? {}, { hide_lyrics: b.hide_lyrics });
      }
      if (!words) return { song: publicSong(p), job: null };
      const f = b.candidate
          ? [
              ...reviewOf(p.song, 0).others,
              ...(await searchLyrics(null, p.song, { query: '' }, 0)).candidates,
            ].find((c) => c.external_id === b.candidate!.external_id)
          : null,
        text = b.lyrics ?? f?.preview;
      p.edited = false;
      p.fixed = f
        ? {
            origin: f.origin,
            external_id: f.external_id,
            preview: f.preview,
            duration_ms: f.duration_ms,
          }
        : {
            origin: b.lyrics ? 'user' : 'model',
            external_id: '',
            ...(text ? { preview: text } : {}),
          };
      return { song: publicSong(p), job: makeJob(id, p, text) };
    }
    if (sub === '/fix/undo') {
      for (const x of jobs.values())
        if (x.id === id && x.job.state === 'running') x.job = { ...x.job, state: 'cancelled' };
      const o = p.before;
      if (!o) throw new ApiFail({ code: 'not_found', message: 'mock', retryable: false }, 404);
      Object.assign(p, o, { before: undefined });
      Object.assign(w.songs.find((x) => x.id === id) ?? {}, {
        title: o.song.title,
        artist: o.song.artist,
      });
      return { song: publicSong(p), job: null };
    }
    if (sub === '/reprocess') {
      const s = (body as { stages: string[] }).stages;
      if (!s.length || s.includes('fetch'))
        throw new ApiFail({ code: 'invalid', message: 'mock', retryable: false } as never, 400);
      if (p.song.mode === 'simple' && s.includes('separate'))
        p.song = {
          ...p.song,
          mode: 'full',
          readiness: { ...p.song.readiness, stems: true, melody: true },
        };
      return makeJob(id, p);
    }
    if (sub === '/leaderboard') return [];
    return w.unhandled;
  };
}
