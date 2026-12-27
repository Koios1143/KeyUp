/**
 * Demo song: melody and lyrics are both original placeholder content of this project. Used only in
 * mock mode.
 */
import type { Chart, Line, Note, Part, Song } from '@/lib/api/types';

const B = 60000 / 84;
type Word = [text: string, ruby: string, notes: [midi: number, beats: number][]];
type Raw = { part: Part; words: Word[]; sub?: string };
const zh = (s: string, n: [number, number][]): Word[] => [...s].map((c, i) => [c, '', [n[i]]]);
const en = (s: string, n: [number, number][]): Word[] =>
  s.split('|').map((c, i) => [c, '', [n[i]]]);
const V1: Raw[] = [
  {
    part: 'a',
    words: zh('末班車開走以後', [
      [64, 0.5],
      [64, 0.5],
      [67, 1],
      [69, 0.5],
      [67, 0.5],
      [64, 0.5],
      [62, 2.5],
    ]),
  },
  {
    part: 'a',
    words: zh('雨還替我留著燈', [
      [60, 0.5],
      [62, 0.5],
      [64, 1],
      [62, 0.5],
      [60, 0.5],
      [57, 0.5],
      [60, 2.5],
    ]),
  },
  {
    part: 'b',
    words: zh('玻璃上有你的輪廓', [
      [64, 0.5],
      [64, 0.5],
      [67, 1],
      [69, 0.5],
      [72, 1],
      [71, 0.5],
      [69, 0.5],
      [67, 2],
    ]),
  },
  {
    part: 'b',
    words: zh('一呼吸就變成霧', [
      [65, 0.5],
      [65, 0.5],
      [64, 1],
      [62, 0.5],
      [62, 0.5],
      [64, 0.5],
      [60, 2.5],
    ]),
  },
];
const CH: Raw[] = [
  {
    part: 'all',
    sub: '唱吧，直到天亮',
    words: [
      [
        '歌',
        'うた',
        [
          [67, 0.5],
          [69, 0.5],
        ],
      ],
      [
        'って',
        '',
        [
          [72, 0.5],
          [71, 0.5],
        ],
      ],
      [
        '夜',
        'よる',
        [
          [69, 0.5],
          [67, 0.5],
        ],
      ],
      ['が', '', [[69, 1]]],
      ['明', 'あ', [[72, 0.5]]],
      [
        'ける',
        '',
        [
          [71, 0.5],
          [69, 0.5],
        ],
      ],
      [
        'まで',
        '',
        [
          [67, 0.5],
          [64, 1.5],
        ],
      ],
    ],
  },
  {
    part: 'all',
    sub: '聲音疊在一起，我就在這裡',
    words: [
      [
        '声',
        'こえ',
        [
          [69, 0.5],
          [71, 0.5],
        ],
      ],
      ['を', '', [[72, 0.5]]],
      [
        '重',
        'かさ',
        [
          [74, 0.5],
          [72, 0.5],
        ],
      ],
      [
        'ねて',
        '',
        [
          [71, 0.5],
          [69, 0.5],
        ],
      ],
      [
        'ここに',
        '',
        [
          [67, 0.5],
          [67, 0.5],
          [69, 0.5],
        ],
      ],
      [
        'いる',
        '',
        [
          [71, 0.5],
          [69, 0.5],
        ],
      ],
      ['よ', '', [[67, 1.5]]],
    ],
  },
  {
    part: 'all',
    words: zh('把沒說完的都唱完', [
      [69, 0.5],
      [69, 0.5],
      [72, 1],
      [71, 0.5],
      [69, 0.5],
      [67, 0.5],
      [69, 1],
      [72, 2],
    ]),
  },
  {
    part: 'all',
    words: zh('就算天亮也不散', [
      [67, 0.5],
      [69, 0.5],
      [71, 1],
      [72, 0.5],
      [71, 0.5],
      [69, 0.5],
      [67, 2.5],
    ]),
  },
];
const V2: Raw[] = [
  {
    part: 'a',
    sub: '沿著河岸的紙燈籠',
    words: en('Pa|per |lights |a|long |the |riv|er', [
      [64, 0.5],
      [64, 0.5],
      [67, 1],
      [69, 0.5],
      [67, 0.5],
      [64, 0.5],
      [62, 0.5],
      [62, 2],
    ]),
  },
  {
    part: 'b',
    sub: '帶走我沒說出口的每個字',
    words: en('car|ry |ev|ery |word |I |nev|er |said', [
      [60, 0.5],
      [62, 0.5],
      [64, 0.5],
      [62, 0.5],
      [64, 1],
      [62, 0.5],
      [60, 0.5],
      [57, 0.5],
      [60, 2],
    ]),
  },
  {
    part: 'a',
    words: zh('我把時間調慢一點', [
      [64, 0.5],
      [64, 0.5],
      [67, 1],
      [69, 0.5],
      [72, 1],
      [71, 0.5],
      [69, 0.5],
      [67, 2],
    ]),
  },
  {
    part: 'b',
    words: zh('讓這一站再長一些', [
      [65, 0.5],
      [65, 0.5],
      [64, 1],
      [62, 0.5],
      [62, 0.5],
      [64, 0.5],
      [62, 0.5],
      [60, 2],
    ]),
  },
];
export const BEATS = 160,
  DURATION = Math.round(BEATS * B);

export function demoChart(): Chart {
  const lines: Line[] = [],
    notes: Note[] = [];
  const put = (raw: Raw[], from: number, tag: string) =>
    raw.forEach((r, i) => {
      let b = from + i * 8;
      const start = b,
        tokens: Line['tokens'] = [],
        line = lines.length;
      for (const [text, ruby, ns] of r.words) {
        const t0 = b;
        for (const [midi, d] of ns) {
          notes.push({
            start_ms: Math.round(b * B),
            end_ms: Math.round((b + d * 0.94) * B),
            midi,
            part: r.part,
            line,
            token: tokens.length,
            confidence: 1,
          });
          b += d;
        }
        tokens.push({
          text,
          start_ms: Math.round(t0 * B),
          end_ms: Math.round(b * B),
          ruby: ruby || null,
          roman: null,
          confidence: 1,
        });
      }
      lines.push({
        id: `${tag}${i}`,
        start_ms: Math.round(start * B),
        end_ms: Math.round(b * B),
        part: r.part,
        background: false,
        tokens,
        translations: r.sub ? { 'zh-Hant': r.sub } : {},
        origin: 'user',
        confidence: 1,
      });
    });
  put(V1, 8, 'v');
  put(CH, 40, 'c');
  put(V2, 88, 'w');
  put(CH, 120, 'd');
  const back = (beat: number, text: string, id: string): Line => ({
    id,
    start_ms: Math.round(beat * B),
    end_ms: Math.round((beat + 1.8) * B),
    part: 'b',
    background: true,
    tokens: [...text].map((c, i, a) => ({
      text: c,
      start_ms: Math.round((beat + (i * 1.8) / a.length) * B),
      end_ms: Math.round((beat + ((i + 1) * 1.8) / a.length) * B),
      ruby: null,
      roman: null,
      confidence: 1,
    })),
    translations: {},
    origin: 'user',
    confidence: 1,
  });
  lines.push(back(70, '不散', 'e0'), back(150, '不散', 'e1'));
  return {
    version: 1,
    song_id: 'demo',
    lines,
    notes,
    offset_ms: 0,
    beats_ms: Array.from({ length: BEATS }, (_, i) => Math.round(i * B)),
    downbeats_ms: [],
  };
}

const CHORDS = [
    [57, 60, 64],
    [53, 57, 60],
    [60, 64, 67],
    [55, 59, 62],
  ],
  hz = (m: number) => 440 * 2 ** ((m - 69) / 12),
  SR = 48000;
/**
 * One period of a waveform, with higher harmonics weaker. Computing the waveform directly is much
 * faster than scheduling thousands of sources in an OfflineAudioContext.
 */
const wave = (harmonics: number[]) =>
  Float32Array.from({ length: 2048 }, (_, i) =>
    harmonics.reduce((x, a, k) => x + a * Math.sin((2 * Math.PI * (k + 1) * i) / 2048), 0),
  );
const SINE = wave([1]),
  SOFT = wave([1, 0, -0.11, 0, 0.04]),
  VOICE = wave([1, 0.62, 0.42, 0.24, 0.12, 0.06]);
type Tone = (
  w: Float32Array,
  midi: number,
  at: number,
  d: number,
  v: number,
  vibrato?: boolean,
) => void;
async function render(kit: (tone: Tone, out: Float32Array) => void): Promise<Blob> {
  await new Promise((r) => setTimeout(r));
  const out = new Float32Array(Math.round((DURATION / 1000) * SR));
  kit((w, midi, at, d, v, vibrato = false) => {
    const f = hz(midi) / SR,
      from = Math.round(at * SR),
      n = Math.min(out.length - from, Math.round((d + 0.06) * SR)),
      up = 0.025 * SR,
      down = 0.06 * SR;
    let ph = 0;
    for (let i = 0; i < n; i++) {
      const t = i / SR;
      ph +=
        vibrato && t > 0.4 ? f * (1 + 0.011 * Math.min(1, (t - 0.4) * 2.5) * Math.sin(35 * t)) : f;
      ph -= Math.floor(ph);
      out[from + i] += w[(ph * 2048) | 0] * v * Math.min(1, i / up, (n - i) / down);
    }
  }, out);
  return wav(out);
}
export function wav(x: Float32Array): Blob {
  const b = new ArrayBuffer(44 + x.length * 2),
    v = new DataView(b),
    s = (p: number, t: string) => [...t].forEach((c, i) => v.setUint8(p + i, c.charCodeAt(0)));
  s(0, 'RIFF');
  v.setUint32(4, 36 + x.length * 2, true);
  s(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, SR, true);
  v.setUint32(28, SR * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  s(36, 'data');
  v.setUint32(40, x.length * 2, true);
  const d = new Int16Array(b, 44);
  for (let i = 0; i < x.length; i++) d[i] = Math.max(-1, Math.min(1, x[i])) * 32767;
  return new Blob([b], { type: 'audio/wav' });
}
/**
 * Synthesize the backing track, lead vocals (a waveform stands in for the voice) and backing
 * vocals.
 */
export async function demoStems(
  chart: Chart,
): Promise<Record<'instrumental' | 'lead' | 'backing', Blob>> {
  const s = B / 1000,
    instrumental = await render((tone, out) => {
      const hit = (at: number, d: number, f: (t: number) => number) => {
        const from = Math.round(at * SR);
        for (let i = 0; i < d * SR && from + i < out.length; i++) out[from + i] += f(i / SR);
      };
      let r = 1;
      const noise = () => (r = (r * 16807) % 2147483647) / 1073741824 - 1;
      for (let q = 0; q < BEATS - 2; q++) {
        const c = CHORDS[Math.floor(q / 4) % 4],
          t = q * s;
        if (q % 4 === 0) for (const m of c) tone(SOFT, m, t, 4 * s, 0.075);
        if (q % 2 === 0) {
          hit(
            t,
            0.16,
            (x) =>
              0.32 *
              Math.sin(2 * Math.PI * (42 * x + 5.5 * (1 - Math.exp(-x * 26)))) *
              (1 - x / 0.16),
          );
          tone(SINE, c[0] - 12, t, 1.5 * s, 0.2);
        } else hit(t, 0.12, (x) => noise() * 0.07 * Math.exp(-x * 38));
        if (q >= 72 && q < 88) tone(SOFT, c[q % 3] + 12, t, 0.9 * s, 0.11);
        for (const h of [0, 0.5]) hit(t + h * s, 0.03, (x) => noise() * 0.018 * Math.exp(-x * 160));
      }
    }),
    lead = await render((tone) => {
      for (const n of chart.notes)
        tone(VOICE, n.midi, n.start_ms / 1000, (n.end_ms - n.start_ms) / 1000, 0.2, true);
    }),
    backing = await render((tone) => {
      for (const n of chart.notes)
        if (n.part === 'all')
          tone(
            SINE,
            n.midi - ([0, 5, 7].includes(n.midi % 12) ? 3 : 4),
            n.start_ms / 1000,
            (n.end_ms - n.start_ms) / 1000,
            0.13,
          );
    });
  return { instrumental, lead, backing };
}
export const demoSong = (base: Song): Song => ({
  ...base,
  id: 'demo',
  title: '末班車以後',
  artist: '示範歌曲',
  album: null,
  lang: 'zh',
  duration_ms: DURATION,
  bpm: 84,
  musical_key: 'C',
  stems: {},
  video: null,
  preview_ms: Math.round(40 * B),
  parts: 2,
  range: { low: 57, high: 74, p10: 60, p90: 71 },
  readiness: {
    playable: true,
    stems: true,
    lyrics: true,
    timing: true,
    melody: true,
    video: false,
  },
  sections: (
    [
      ['intro', 0, 8],
      ['verse', 8, 40],
      ['chorus', 40, 72],
      ['solo', 72, 88],
      ['verse', 88, 120],
      ['chorus', 120, 152],
      ['outro', 152, 160],
    ] as const
  ).map(([kind, a, b]) => ({ kind, start_ms: Math.round(a * B), end_ms: Math.round(b * B) })),
});
