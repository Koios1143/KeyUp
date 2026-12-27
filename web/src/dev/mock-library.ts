/**
 * Demo data for the song pages: melody contour, beats, and audible previews.
 * URL options: ?songs=N (the library has N songs), ?long (very long titles), ?plain (no cover),
 * ?noartist (artist not filled in), ?old (old songs without beats), ?silent (no preview audio).
 * ?real=<folder URL> (for screenshots, same as ?real on the stage): song 0 becomes that real song,
 * and the rest get real artwork according to library.json one level up. The files are in
 * .cache/shot-songs and must be served by the test server; if they cannot be read, the demo data
 * stays.
 */
import type { Profile, Song } from '@/lib/api';
import type { Beats } from '@/lib/api/types/Beats';
import { realSong } from '@/stage/demo/real';
import { mockChart } from './mock-profile';

const flags = new URLSearchParams(location.search),
  D36 = '0123456789abcdefghijklmnopqrstuvwxyz';
const seed = (s: Song) => Number(s.id.replace(/\D/g, '')) || 1;
/** Number of songs the list shows; below 20, other demo data still needs the original songs. */
export const SHOWN = Number(flags.get('songs')) || Infinity;
export function mockContour(s: Song): string | null {
  const { notes } = mockChart(s);
  if (!notes.length) return null;
  const lo = Math.min(...notes.map((n) => n.midi)),
    hi = Math.max(...notes.map((n) => n.midi)),
    step = s.duration_ms / 64;
  let out = '';
  for (let i = 0; i < 64; i++) {
    const m = notes
      .filter((n) => n.start_ms < (i + 1) * step && n.end_ms > i * step)
      .map((n) => n.midi)
      .sort((a, b) => a - b);
    out += m.length ? D36[Math.round(((m[m.length >> 1] - lo) / Math.max(1, hi - lo)) * 35)] : '.';
  }
  return out;
}
type Shot = {
  /** The first demo account becomes this person */
  me?: {
    name?: string;
    avatar?: string;
    banner?: string;
    color?: string;
  };
  songs: {
    folder?: string;
    cover?: string | null;
    title?: string;
    artist?: string;
    lang?: string;
    duration_ms?: number;
    difficulty?: number;
    days: number | null;
  }[];
};
const folder = (flags.get('real') ?? '').replace(/\/?$/, '/'),
  up = new URL('../', new URL(folder, location.origin)).href,
  realBeats = new Map<string, Beats>();
export const real = ((): Shot | null => {
  if (!flags.get('real')) return null;
  try {
    const x = new XMLHttpRequest();
    x.open('GET', `${up}library.json`, false);
    x.send();
    return x.status === 200 ? (JSON.parse(x.responseText) as Shot) : null;
  } catch {
    return null;
  }
})();
/** The demo account is replaced by `me` from library.json. */
export const realMe = (p: Profile): Profile => {
  const m = real?.me;
  return m
    ? {
        ...p,
        name: m.name ?? p.name,
        avatar: m.avatar ? up + m.avatar : null,
        banner: m.banner ? up + m.banner : null,
        card: { ...p.card, color: m.color ?? p.card.color },
      }
    : p;
};
/** Swap them in while the list is built, so the real songs are there from the first render. */
function useReal(base: Song[]) {
  if (!real) return;
  const now = Date.now();
  real.songs.slice(0, base.length).forEach((r, i) => {
    const s = base[i],
      x = r.folder ? realSong(`${up}${r.folder}`) : null,
      { folder: _, cover, days, ...own } = r;
    Object.assign(s, { artist: s.artist }, x ? { ...x.song, id: s.id } : {}, own, {
      last_played_at: days === null ? null : now - days * 864e5,
      play_count: days === null ? 0 : 1 + (i % 5),
    });
    s.cover = cover ? { path: up + cover, mime: 'image/jpeg', bytes: 5e4, gain_db: 0 } : null;
    if (x) {
      s.stems = { original: x.song.stems.original };
      realBeats.set(s.id, { beats_ms: x.chart.beats_ms, downbeats_ms: x.chart.downbeats_ms ?? [] });
    }
  });
}
/** The tempo drifts slightly, like a human performance, so it cannot be derived from BPM alone. */
export function mockBeats(s: Song): Beats {
  const own = realBeats.get(s.id);
  if (own) return own;
  if (flags.has('old')) return { beats_ms: [], downbeats_ms: [] };
  const beats: number[] = [],
    beat = 60000 / (s.bpm ?? 100),
    k = seed(s);
  for (let t = 380 + (k % 5) * 40, i = 0; t < s.duration_ms - 1500; i++) {
    beats.push(Math.round(t));
    t += beat * (1 + 0.025 * Math.sin(i / 11 + k));
  }
  return { beats_ms: beats, downbeats_ms: beats.filter((_, i) => i % 4 === 0) };
}
const sounds = new Map<string, string>();
/**
 * A short tone on every beat (higher on the first) plus the melody, for comparing with the pulsing
 * on screen.
 */
function sound(s: Song) {
  const old = sounds.get(s.id);
  if (old) return old;
  const rate = 8000,
    n = Math.round((s.duration_ms / 1000) * rate),
    x = new Float32Array(n),
    b = mockBeats({ ...s }),
    strong = new Set(b.downbeats_ms);
  for (const o of mockChart(s).notes) {
    const f = 440 * 2 ** ((o.midi - 69) / 12),
      a = Math.round((o.start_ms * rate) / 1000),
      z = Math.min(n, Math.round((o.end_ms * rate) / 1000));
    for (let i = a; i < z; i++)
      x[i] +=
        Math.sin(((i - a) / rate) * f * 6.2832) * 0.16 * Math.min(1, (i - a) / 160, (z - i) / 400);
  }
  for (const t of b.beats_ms) {
    const a = Math.round((t * rate) / 1000),
      f = strong.has(t) ? 1760 : 1100;
    for (let i = 0; i < 400 && a + i < n; i++)
      x[a + i] += Math.sin((i / rate) * f * 6.2832) * 0.6 * Math.exp(-i / 70);
  }
  const v = new DataView(new ArrayBuffer(44 + n * 2)),
    w = (o: number, t: string) => [...t].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, 'RIFF');
  v.setUint32(4, 36 + n * 2, true);
  w(8, 'WAVEfmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  w(36, 'data');
  v.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) v.setInt16(44 + i * 2, Math.max(-1, Math.min(1, x[i])) * 32000, true);
  const url = URL.createObjectURL(new Blob([v], { type: 'audio/wav' }));
  sounds.set(s.id, url);
  if (sounds.size > 12) {
    const k = sounds.keys().next().value!;
    URL.revokeObjectURL(sounds.get(k)!);
    sounds.delete(k);
  }
  return url;
}
/**
 * Fill in fields and adjust the count from the URL; audio and contour are generated only when
 * needed.
 */
export function mockLibrary(base: Song[]) {
  useReal(base);
  const want = Number(flags.get('songs')) || base.length;
  for (let i = base.length; i < want; i++) {
    const s = base[i % 20],
      n = Math.floor(i / 20) + 1;
    base.push({
      ...s,
      id: `song${i}`,
      title: `${s.title} ${n}`,
      difficulty: 1 + ((i * 0.37) % 9),
      added_at: s.added_at - n * 864e5,
    });
  }
  for (const [i, s] of base.entries()) {
    if (flags.has('long')) {
      s.title = `${s.title}（電視劇片頭曲・二十週年紀念演唱會現場完整重新錄音版本）`;
      s.artist = `${s.artist}與國立交響樂團、兒童合唱團及特別來賓共同演出`;
    }
    if (flags.has('plain')) setTimeout(() => (s.cover = null));
    if (flags.has('noartist') || (i === 5 && !real)) s.artist = '';
    if (realBeats.has(s.id)) continue;
    if (!flags.has('old')) {
      let c: string | null | undefined;
      Object.defineProperty(s, 'contour', {
        enumerable: true,
        get: () => (c === undefined ? (c = s.readiness.melody ? mockContour(s) : null) : c),
      });
      Object.assign(s, {
        difficulty_parts: {
          range: (i * 0.23) % 1,
          leaps: (i * 0.41) % 1,
          speed: (i * 0.31) % 1,
          runs: (i * 0.17) % 1,
          long_notes: (i * 0.53) % 1,
          estimated: i % 6 === 4,
        },
      });
    }
    if (!flags.has('silent'))
      s.stems = {
        ...s.stems,
        original: {
          mime: 'audio/wav',
          bytes: 4e6,
          gain_db: 0,
          get path() {
            return sound(s);
          },
        } as Song['stems'][string],
      };
  }
}
