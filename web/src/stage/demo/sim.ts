/** Demo singers: with glides and vibrato, and they also sing off pitch. Used only in mock mode. */
import type {
  Chart,
  Judge,
  LineScore,
  Note,
  Part,
  Performance,
  PitchFrame,
  QueueItem,
  Rank,
  Tip,
  TechniqueHit,
} from '@/lib/api/types';
import { applyPlan, EACH } from '@/lib/take/plan';
import { credit } from '../chart/hits';
import type { Stage } from '../stage.svelte';

/** Add `ace` to the URL: the first singer is almost always on pitch, for seeing PERFECT. */
const ACE = typeof location !== 'undefined' && new URLSearchParams(location.search).has('ace');
const rnd = (x: number) => {
  const v = Math.sin(x * 127.1) * 43758.545;
  return v - Math.floor(v);
};
function sing(n: Note, t: number, w: number): number {
  const seed = n.start_ms * 0.0131,
    r = ACE && !w ? 0.5 : rnd(seed + w * 3.7),
    e = (t - n.start_ms) / 1000,
    left = (n.end_ms - t) / 1000,
    d = (n.end_ms - n.start_ms) / 1000;
  let m = n.midi;
  m -= Math.max(0, 0.11 - e) * (r > 0.55 ? 14 : 4);
  m += (rnd(seed + w) - 0.5) * 0.3 + Math.sin((t / 1000) * 3.1 + w) * 0.08;
  if (r < 0.16) m -= 0.9 * Math.max(0.25, 1 - e * 2.4);
  if (d > 1 && e > 0.5) m += Math.sin((t / 1000) * 36) * 0.32 * Math.min(1, (e - 0.5) * 3);
  if (d > 1 && r < 0.4 && left < 0.3) m -= (0.3 - left) * 2.6;
  return m;
}
const mine = (n: Note, p: Part) => p === 'all' || n.part === 'all' || n.part === p;
const rank = (n: number): Rank =>
    n >= 98
      ? 'sss_plus'
      : n >= 95
        ? 'sss'
        : n >= 90
          ? 'ss'
          : n >= 85
            ? 's'
            : n >= 80
              ? 'aaa'
              : n >= 75
                ? 'aa'
                : n >= 70
                  ? 'a'
                  : 'b',
  judge = (n: number): Judge =>
    n >= 85 ? 'perfect' : n >= 70 ? 'great' : n >= 50 ? 'good' : 'miss';
const TIPS: Tip[] = ['flat', 'late_start', 'dropped_tail', 'unstable', 'slow_slide'];
function lineScores(c: Chart, p: Part, w: number): LineScore[] {
  return c.lines.flatMap((l, i): LineScore[] => {
    if (l.background) return [];
    const ns = c.notes.filter((n) => n.line === i && mine(n, p));
    if (!ns.length) return [];
    let s = 0,
      k = 0;
    for (const n of ns)
      for (let t = n.start_ms; t < n.end_ms; t += 20) {
        s += credit(sing(n, t, w) - n.midi);
        k++;
      }
    const score = Math.min(
      100,
      (s / k) * 100 - (ACE && !w ? 0 : rnd(i * 5.1 + w) * 14) + 4 + (ACE && !w ? 8 : 0),
    );
    return [
      {
        line_id: l.id,
        score,
        judge: judge(score),
        cents_offset: score > 88 ? 3 : -18 - rnd(i) * 30,
        timing_ms: rnd(i + 2) * 60,
        tip: score > 88 ? 'accurate' : TIPS[i % TIPS.length],
      },
    ];
  });
}
const ORNAMENTS: TechniqueHit[] = [
  { kind: 'vibrato', start_ms: 9000, end_ms: 10000 },
  { kind: 'vibrato', start_ms: 19000, end_ms: 20000 },
  { kind: 'scoop', start_ms: 29000, end_ms: 29300 },
];
export function simulated(c: Chart, item: QueueItem): Performance[] {
  const plan = item.relay?.plan,
    chart = applyPlan(c, plan);
  return item.singers.map((s, w) => {
    const part = plan ? s.part : EACH[w],
      lines = lineScores(
        chart,
        plan || (item.song.parts > 1 && item.singers.length > 1) ? s.part : 'all',
        w,
      ),
      avg = lines.reduce((a, l) => a + l.score, 0) / lines.length,
      total = Math.min(100, avg + 1.2);
    return {
      id: `demo${w}`,
      song_id: item.song.id,
      song_title: item.song.title,
      song_artist: item.song.artist,
      profile_id: s.profile?.id ?? null,
      part,
      key: item.key,
      rate: item.rate,
      partners: [],
      personal_best: w === 0,
      sung_at: Date.now(),
      recording: item.record && s.profile && !item.unrecorded.includes(s.profile.id) ? '#' : null,
      room_id: null,
      take: item.id,
      relay: plan || null,
      score: {
        total,
        rank: rank(total),
        bonus: 1.2,
        breakdown: {
          pitch: avg + 1,
          stability: avg - 6,
          expression: avg - 3,
          rhythm: avg + 2,
          long_tone: avg - 9,
          technique: 61,
        },
        lines,
        techniques: ORNAMENTS,
        max_combo: 31,
        coverage: 1,
        difficulty: 'normal',
        trace_hop_ms: 20,
        trace: [],
      },
    };
  });
}
/** Send demo singing and scores according to the current playback position. */
export function attach(stage: Stage): () => void {
  let last = 0;
  const sums = new Map<Part, { s: number; n: number; combo: number; line: string }>();
  const id = setInterval(() => {
    const e = stage.engine,
      p = stage.prep;
    if (!e?.playing || !p || !stage.singers.length) return;
    const now = e.position() - 40;
    if (now < last || now - last > 500) {
      last = now;
      return;
    }
    const key = stage.engine ? (stage.transportKey ?? 0) : 0;
    stage.singers.forEach((v, w) => {
      const frames: PitchFrame[] = [],
        sum = sums.get(v.part) ?? { s: 0, n: 0, combo: 0, line: '' };
      sums.set(v.part, sum);
      for (let t = Math.ceil(last / 10) * 10; t < now; t += 10) {
        const n = p.notes.find((x) => t >= x.start_ms && t < x.end_ms && mine(x, v.scorePart)),
          m = n ? sing(n, t, w) : null;
        frames.push({ t_ms: t, midi: m === null ? null : m + key, confidence: 0.9, rms_db: -18 });
        if (n && m !== null) {
          sum.s += credit(m - n.midi);
          sum.n++;
        }
      }
      e.pushPitch(v.part, frames);
      const done = p.lines
        .filter(
          (l) =>
            !l.background &&
            l.end_ms <= now &&
            l.end_ms > now - 400 &&
            (v.scorePart === 'all' || l.part === 'all' || l.part === v.scorePart),
        )
        .pop();
      if (sum.n && Math.floor(now / 200) !== Math.floor(last / 200)) {
        const fresh =
          done && done.id !== sum.line
            ? lineScores(p.chart, v.scorePart, w).find((x) => x.line_id === done.id)
            : undefined;
        if (fresh) {
          sum.line = fresh.line_id;
          sum.combo++;
        }
        e.pushLive({
          part: v.part,
          total: (sum.s / sum.n) * 100,
          combo: sum.combo,
          last_line: fresh ?? null,
          techniques: ORNAMENTS.filter((x) => x.end_ms <= now && x.end_ms > now - 600),
        });
      }
    });
    last = now;
  }, 33);
  return () => clearInterval(id);
}
