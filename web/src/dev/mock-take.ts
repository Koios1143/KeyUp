/**
 * Demo data for performance replay and video export: `/results/<id>`.
 * `relay-a|b|c` (three-person relay), `gap-a|c` (three-person relay where one person has no
 * recording), `duet-a|b` (two singing together), `crew-a` (eight-person relay), `solo` (one person,
 * key +2, 1.1x speed), `gone` (the song has been deleted).
 * URL parameters: `clip=URL` (the song's video), `noart` (no cover), `aac=URL` (a test service that
 * takes WAV and returns M4A; without it the browser encodes), `sound` (actually play audio; muted
 * by default), `mixfail` (mixing fails).
 */
import { ApiFail, BASE } from '@/lib/api/client';
import type {
  Chart,
  Judge,
  LineScore,
  Part,
  Performance,
  Profile,
  ScoreResult,
  Song,
} from '@/lib/api/types';
import type { Take } from '@/lib/api/types/Take';
import type { TakeMix } from '@/lib/api/types/TakeMix';
import type { TakeVoice } from '@/lib/api/types/TakeVoice';
import { ramps, type Span } from '@/lib/take/envelope';
import { levelAt } from '@/lib/take/range';
import { applyPlan, EACH } from '@/lib/take/plan';
import { demoChart, demoSong, demoStems, DURATION, wav } from '@/stage/demo/song';
import { rankOf } from './mock-profile';

const Q = new URLSearchParams(location.search),
  here = location.pathname.startsWith('/results'),
  SR = 48000,
  HOP = 20;
let away = Q.has('away');
type Def = {
  id: string;
  plan: string | null;
  who: [suffix: string, profile: number, total: number, recorded: boolean][];
  rate: number;
  key: number;
  gone?: boolean;
};
const PLAN = 'abcabc**cabc**a*ab';
const DEFS: Def[] = [
  {
    id: 'relay',
    plan: PLAN,
    who: [
      ['-a', 0, 92.36, true],
      ['-b', 1, 84.12, true],
      ['-c', 2, 88.75, true],
    ],
    rate: 1,
    key: 0,
  },
  {
    id: 'gap',
    plan: PLAN,
    who: [
      ['-a', 0, 90.1, true],
      ['-b', 1, 81.5, false],
      ['-c', 2, 86.4, true],
    ],
    rate: 1,
    key: 0,
  },
  {
    id: 'duet',
    plan: null,
    who: [
      ['-a', 0, 89.94, true],
      ['-b', 1, 93.02, true],
    ],
    rate: 1,
    key: -1,
  },
  {
    id: 'crew',
    plan: 'abcdefgh**abcd**ef',
    who: ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'].map((x, i): [string, number, number, boolean] => [
      `-${x}`,
      i,
      95 - i * 3.17,
      true,
    ]),
    rate: 1,
    key: 0,
  },
  { id: 'solo', plan: null, who: [['', 0, 91.27, true]], rate: 1.1, key: 2 },
  { id: 'gone', plan: null, who: [['', 0, 80.4, true]], rate: 1, key: 0, gone: true },
];
const rand = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const mine = (n: { part: Part }, part: Part | null) =>
  part === null || n.part === part || n.part === 'all';

/** Sing a pitch trace and per-line results from a total score. */
function sing(c: Chart, part: Part | null, total: number, key: number, seed: number): ScoreResult {
  const r = rand(seed * 97 + 3),
    trace = new Array<number>(Math.ceil(DURATION / HOP)).fill(0),
    lines: LineScore[] = [];
  let run = 0,
    best = 0;
  c.lines.forEach((l, i) => {
    if (l.background || !mine(l, part)) return;
    const score = Math.max(20, Math.min(100, total + (r() - 0.42) * 22 - (r() > 0.92 ? 30 : 0))),
      judge: Judge =
        score >= 90 ? 'perfect' : score >= 75 ? 'great' : score >= 50 ? 'good' : 'miss',
      off = (r() - 0.5) * (100 - score) * 1.6,
      late = (r() - 0.4) * 90;
    lines.push({
      line_id: l.id,
      score,
      judge,
      cents_offset: off,
      timing_ms: late,
      tip: score >= 90 ? 'accurate' : off > 0 ? 'sharp' : 'flat',
    });
    run = judge === 'miss' ? 0 : run + 1;
    best = Math.max(best, run);
    let prev = 0;
    for (const n of c.notes) {
      if (n.line !== i) continue;
      for (let t = n.start_ms + late; t < n.end_ms + late * 0.5; t += HOP) {
        const u = (t - n.start_ms - late) / 1000,
          goal = n.midi + key + off / 100,
          m =
            goal +
            (prev ? (prev - goal) * Math.exp(-u * 30) : -Math.exp(-u * 26)) +
            (n.end_ms - n.start_ms > 900 && u > 0.35
              ? 0.35 * Math.sin(u * 35)
              : 0.08 * Math.sin(u * 17));
        const k = Math.round(t / HOP);
        if (k >= 0 && k < trace.length) trace[k] = Math.round(m * 100);
      }
      prev = n.midi + key + off / 100;
    }
  });
  return {
    total,
    rank: rankOf(total),
    bonus: 1.2,
    breakdown: {
      pitch: total + 2,
      stability: total - 6,
      expression: total - 3,
      rhythm: total + 1,
      long_tone: total - 8,
      technique: 58,
    },
    lines,
    techniques: [],
    max_combo: best,
    coverage: 1,
    difficulty: 'normal',
    trace_hop_ms: HOP,
    trace,
  };
}
const LEAD = 1500;
/**
 * Same as the server's `windows`: keep an extra 1.5 seconds before and after, and split in the
 * middle where it meets another singer's line.
 */
function spans(c: Chart, hit: (p: Part) => boolean): Span[] {
  const l = c.lines.filter((x) => !x.background),
    out: Span[] = [];
  l.forEach((x, i) => {
    if (!hit(x.part)) return;
    let a = Math.max(0, x.start_ms - LEAD),
      b = x.end_ms + LEAD;
    const p = l[i - 1],
      n = l[i + 1];
    if (p && !hit(p.part)) a = Math.max(a, (p.end_ms + x.start_ms) / 2);
    if (n && !hit(n.part)) b = Math.min(b, (x.end_ms + n.start_ms) / 2);
    const o = out[out.length - 1];
    if (o && a <= o[1]) o[1] = Math.max(o[1], b);
    else out.push([a, b]);
  });
  return out;
}

export function takeMock(world: {
  songs: Song[];
  profiles: Profile[];
  performances: Performance[];
}) {
  const base = demoChart(),
    song: Song = {
      ...demoSong(world.songs[0]),
      cover: here && Q.has('noart') ? null : world.songs[0].cover,
      video:
        here && Q.get('clip')
          ? { path: Q.get('clip')!, mime: 'video/mp4', bytes: 3, gain_db: 0 }
          : null,
    };
  const extra = (i: number): Profile => {
    const [name, color, pattern] = (
      [
        ['Alexandria M.', '#d3c4ff', 'discs'],
        ['서윤', '#b8e0c8', 'scales'],
        ['陳以安', '#ff8a7a', 'tiles'],
        ['小林', '#5a84e8', 'notes'],
      ] as const
    )[i - 4];
    return {
      ...world.profiles[1],
      id: `x${i}`,
      name,
      title: null,
      card: { layout: 'banner', color, pattern, badges: [] },
      level: 3 + i,
    };
  };
  const person = (i: number) => (i < 4 ? world.profiles[i] : extra(i));
  const built = DEFS.map((d) => {
    const chart = applyPlan(base, d.plan),
      relay = !!d.plan,
      all = d.who.map(([x, p, total, on], i): Performance => ({
        id: d.id + x,
        song_id: d.gone ? 'deleted' : 'demo',
        song_title: song.title,
        song_artist: song.artist,
        profile_id: person(p).id,
        part: relay || d.id === 'duet' ? EACH[i] : 'a',
        key: d.key,
        rate: d.rate,
        partners: d.who.filter((y) => y[0] !== x).map((y) => person(y[1]).id),
        personal_best: i === 0,
        sung_at: Date.now() - 36e5,
        take: `take-${d.id}`,
        relay: d.plan,
        voice: on ? { rate: d.rate, keys: [{ at_ms: 0, key: d.key }], fx: null } : null,
        recording: on ? `${BASE}/performances/${d.id + x}/voice` : null,
        score: sing(
          d.id === 'solo' || d.id === 'gone' ? base : chart,
          d.who.length > 1 ? EACH[i] : null,
          total,
          d.key,
          i + 5,
        ),
      }));
    const voices: TakeVoice[] = all
        .filter((p) => p.voice)
        .map((p, i) => ({
          performance_id: p.id,
          meta: p.voice!,
          windows: relay ? spans(chart, (x) => x === p.part || x === 'all') : [],
          gain_db: [2.5, -1, 0.5, 1][i % 4],
        })),
      silent = new Set(all.filter((p) => !p.voice).map((p) => p.part));
    const take: Take = {
      id: `take-${d.id}`,
      song: d.gone ? null : song,
      performances: all.map((p) => ({ ...p, score: p.score && { ...p.score, trace: [] } })),
      profiles: d.who.map((w) => person(w[1])),
      voices,
      fill: relay && silent.size ? spans(chart, (x) => silent.has(x)) : [],
    };
    return { d, chart, all, take };
  });
  const of = (id: string) => built.find((b) => b.all.some((p) => p.id === id));
  let stems: Promise<Record<'instrumental' | 'lead' | 'backing', AudioBuffer>> | null = null;
  const decode = async (b: Blob) =>
      new OfflineAudioContext(1, 1, SR).decodeAudioData(await b.arrayBuffer()),
    sources = () =>
      (stems ??= demoStems(base).then(async (s) => ({
        instrumental: await decode(s.instrumental),
        lead: await decode(s.lead),
        backing: await decode(s.backing),
      })));
  /** Sing the trace with a simple waveform. Times are recording times. */
  const voice = (p: Performance): AudioBuffer => {
    const n = Math.round((DURATION / 1000 / p.rate) * SR),
      b = new AudioBuffer({ length: n, sampleRate: SR, numberOfChannels: 1 }),
      x = b.getChannelData(0),
      tr = p.score!.trace;
    let ph = 0,
      amp = 0,
      f = 0;
    for (let i = 0; i < n; i++) {
      const m = tr[Math.floor((i * 1000 * p.rate) / SR / HOP)];
      if (m) f = 440 * 2 ** ((m / 100 - 69) / 12);
      amp += ((m ? 1 : 0) - amp) * 0.0012;
      if (amp < 1e-4) continue;
      ph += (2 * Math.PI * f) / SR;
      x[i] =
        amp *
        0.22 *
        (Math.sin(ph) + 0.5 * Math.sin(2 * ph) + 0.3 * Math.sin(3 * ph) + 0.12 * Math.sin(5 * ph));
    }
    return b;
  };
  const render = async (
    length: number,
    channels: number,
    wire: (c: OfflineAudioContext) => void,
  ) => {
    const c = new OfflineAudioContext(channels, length, SR);
    wire(c);
    return c.startRendering();
  };
  const stretched = (b: AudioBuffer, rate: number) =>
    rate === 1
      ? Promise.resolve(b)
      : render(Math.round(b.length / rate), 1, (c) => {
          const s = c.createBufferSource();
          s.buffer = b;
          s.playbackRate.value = rate;
          s.connect(c.destination);
          s.start();
        });
  const file = async (id: string, rest: string): Promise<Blob | null> => {
    const b = of(id),
      p = b?.all.find((x) => x.id === id);
    if (!b || !p) return null;
    if (rest === 'voice') return wav(voice(p).getChannelData(0));
    const kind = rest.slice(5) as 'lead';
    const s = (await sources())[kind];
    return s ? wav((await stretched(s, p.rate)).getChannelData(0)) : null;
  };
  const mixed = async (id: string, m: TakeMix): Promise<Blob> => {
    const b = of(id)!,
      rate = b.all[0].rate,
      s = await sources(),
      length = Math.round((DURATION / 1000 / rate) * SR),
      parts = await Promise.all(
        (['instrumental', 'backing', 'lead'] as const).map((k) => stretched(s[k], rate)),
      ),
      all = await render(length, 2, (c) => {
        const bus = c.createDynamicsCompressor();
        bus.threshold.value = -3;
        bus.knee.value = 0;
        bus.ratio.value = 20;
        /* Cancel the makeup gain the compressor adds automatically */
        const trim = c.createGain();
        trim.gain.value = 10 ** (-1.71 / 20);
        bus.connect(trim).connect(c.destination);
        const play = (buf: AudioBuffer, gain: number, at = 0, w: Span[] = []) => {
          if (!gain) return;
          const n = c.createBufferSource(),
            g = c.createGain(),
            e = c.createGain();
          n.buffer = buf;
          g.gain.value = gain;
          ramps(w, 0).forEach((q, i) => {
            const t = Math.max(0, q.t / 1000 / rate + at);
            if (i) e.gain.linearRampToValueAtTime(q.v, t);
            else e.gain.setValueAtTime(q.v, t);
          });
          n.connect(g).connect(e).connect(bus);
          n.start(Math.max(0, at), Math.max(0, -at));
        };
        play(parts[0], m.instrumental);
        play(parts[1], m.backing);
        play(parts[2], m.lead);
        if (m.fill) play(parts[2], 1 - Math.min(1, m.lead), 0, b.take.fill);
        for (const v of m.voices) {
          const p = b.all.find((x) => x.id === v.performance_id)!,
            w = b.take.voices.find((x) => x.performance_id === p.id)!.windows;
          play(voice(p), v.gain, v.delay_ms / 1000, w);
        }
      });
    // Only one segment is wanted: same as the server, mix the whole thing and then cut it
    const from = m.start_ms ?? 0,
      to = m.end_ms ?? DURATION,
      cut = {
        from,
        to,
        in: m.start_ms ? m.fade_in_ms : 0,
        out: m.end_ms ? m.fade_out_ms : 0,
        ends: !!m.end_ms,
      },
      i0 = Math.round((from / 1000 / rate) * SR),
      n = Math.max(1, Math.round((to / 1000 / rate) * SR) - i0),
      out = new AudioBuffer({ length: n, sampleRate: SR, numberOfChannels: 2 });
    for (const k of [0, 1]) {
      const x = out.getChannelData(k);
      x.set(all.getChannelData(k).subarray(i0, i0 + n));
      for (let i = 0; i < n; i++) x[i] *= levelAt(cut, from + (i * 1000 * rate) / SR, rate);
    }
    if (m.format === 'flac') return wav(out.getChannelData(0));
    if (Q.get('aac')) {
      const l = out.getChannelData(0);
      return (await fetch(Q.get('aac')!, { method: 'POST', body: wav(l) })).blob();
    }
    const mb = await import('mediabunny'),
      target = new mb.BufferTarget(),
      o = new mb.Output({ format: new mb.Mp4OutputFormat({ fastStart: 'in-memory' }), target }),
      src = new mb.AudioBufferSource({
        codec: 'aac',
        quality: new mb.Quality({ bitrate: 192_000 }),
      });
    o.addAudioTrack(src);
    await o.start();
    await src.add(out);
    src.close();
    await o.finalize();
    return new Blob([target.buffer!], { type: 'audio/mp4' });
  };
  if (here) {
    // No sound may come out of the speakers during tests: audio connected to the output is zeroed
    // first.
    if (!Q.has('sound')) {
      const plain = AudioNode.prototype.connect as (this: AudioNode, ...a: unknown[]) => unknown;
      AudioNode.prototype.connect = function (this: AudioNode, to: unknown, ...a: unknown[]) {
        if (to instanceof AudioDestinationNode && to.context instanceof AudioContext) {
          const g = to.context.createGain();
          g.gain.value = 0;
          plain.call(g, to);
          return plain.call(this, g, ...a);
        }
        return plain.call(this, to, ...a);
      } as typeof AudioNode.prototype.connect;
    }
    const real = window.fetch;
    window.fetch = async (input, init) => {
      const u = new URL(
          typeof input === 'string' ? input : input instanceof URL ? input.href : input.url,
          location.href,
        ),
        m = u.pathname.match(/^\/api\/v1\/performances\/([^/]+)\/(voice|stem\/\w+)$/);
      if (!m) return real(input, init);
      const b = await file(m[1], m[2]);
      if (init?.signal?.aborted) throw new DOMException('aborted', 'AbortError');
      return b
        ? new Response(b, { headers: { 'content-length': String(b.size) } })
        : new Response('{"code":"not_found","message":"mock","retryable":false}', { status: 404 });
    };
  }
  return async (method: string, p: string, body: unknown): Promise<unknown> => {
    if (p === '/songs/deleted' || p === '/songs/deleted/chart')
      throw new ApiFail({ code: 'not_found', message: 'mock', retryable: false }, 404);
    // `?away`: the song files were removed by automatic cleanup and come back 3 seconds after
    // pressing download
    if (away && p === '/songs/demo') return { ...song, away: true };
    if (away && p === '/imports' && method === 'POST') {
      setTimeout(() => (away = false), 3000);
      return { id: 'fetch', state: 'running' };
    }
    if (here && p === '/songs/demo') return song;
    if (here && p === '/songs/demo/chart') return base;
    const m = p.match(/^\/performances\/([^/]+)(?:\/(take|mix|delay))?$/),
      b = m && of(m[1]);
    if (!m || !b) return undefined;
    if (method === 'GET' && !m[2]) return b.all.find((x) => x.id === m[1]);
    if (m[2] === 'take') return structuredClone(away ? { ...b.take, song: null } : b.take);
    // Auto alignment: a is certain, b is only a suggestion, and the others cannot be told
    if (m[2] === 'delay') {
      await new Promise((ok) => setTimeout(ok, 900));
      return /-a$|^solo$/.test(m[1])
        ? { delay_ms: -87, sure: true, by: 'speaker' }
        : m[1].endsWith('-b')
          ? { delay_ms: -140, sure: false, by: 'singing' }
          : { delay_ms: null, sure: false, by: null };
    }
    if (m[2] === 'mix') {
      if (Q.has('mixfail'))
        throw new ApiFail({ code: 'internal', message: 'mock', retryable: true }, 500);
      return { download_url: URL.createObjectURL(await mixed(m[1], body as TakeMix)) };
    }
    return undefined;
  };
}
