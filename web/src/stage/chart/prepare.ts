import type { Chart, Line, Note, Part, Token } from '@/lib/api/types';

export type PLine = Line & {
  index: number;
  /** 兩行版面的上（0）或下（1、2…） */ slot: number;
  paragraph: number;
  /** 同時出現的背景和聲 */ under: Line[];
  /** 連同和聲一起唱完的時間 */ until: number;
  lastNote: number;
};
export type Paragraph = {
  start: number;
  end: number;
  first: number;
  last: number;
  low: number;
  high: number;
};
export type Prepared = {
  chart: Chart;
  lines: PLine[];
  notes: Note[];
  paragraphs: Paragraph[];
  parts: Part[];
  /** 各分部是否有同時但不同音高的段落 */ overlapping: boolean;
  /** 一個人唱全部時，和別的分部同時但不同音的音 */ rivals: Map<Note, Rival>;
  /** 用說的句子的時間：沒有要唱準的音，只看節奏 */ said: [number, number][];
  /** 沒有時間的歌詞，整份列出讓人自己捲動；這時 lines 是空的 */ text: Line[] | null;
  end: number;
  ends: Float64Array;
};

/** 只能擇一的音：`own` 是同一句（或只有這個音），`others` 是同時的別句。 */
export type Rival = { own: Note[]; others: Note[][] };

/** 間隔超過這個長度就算間奏，歌詞先收起來。 */
export const GAP_MS = 5000;
const MIN_SPAN = 14;

/** 套用整體位移，之後所有模組都不必再管 offset_ms。 */
export function shifted(c: Chart): Chart {
  const o = c.offset_ms;
  if (!o) return c;
  const f = <T extends { start_ms: number; end_ms: number }>(x: T): T => ({
    ...x,
    start_ms: Math.max(0, x.start_ms + o),
    end_ms: Math.max(0, x.end_ms + o),
  });
  return {
    ...c,
    offset_ms: 0,
    notes: c.notes.map(f),
    lines: c.lines.map((l) => ({ ...f(l), tokens: l.tokens.map(f) })),
    beats_ms: c.beats_ms.map((b) => Math.max(0, b + o)),
  };
}
/** 純文字歌詞：所有句子的開始時間都一樣。 */
export const isUntimed = (c: Chart) => {
  const l = c.lines;
  return (
    l.length > 0 &&
    l.every((x) => x.start_ms === l[0].start_ms) &&
    (l.length > 1 || l[0].end_ms <= l[0].start_ms)
  );
};
const CJK = /[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]/,
  unit = (s: string) =>
    s.match(
      /[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]|[^\s\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]+\s*|\s+/g,
    ) ?? [];
/** 只有整句時間：一整句是一個 token，或每個字的時間都相同、都沒有長度。 */
export function lineTimed(l: Line): boolean {
  const k = l.tokens;
  if (!k.length) return false;
  if (k.length === 1)
    return (
      k[0].end_ms <= k[0].start_ms || unit(k[0].text.trim()).length > (CJK.test(k[0].text) ? 2 : 1)
    );
  return (
    k.every((x) => x.end_ms <= x.start_ms) ||
    k.every((x) => x.start_ms === k[0].start_ms && x.end_ms === k[0].end_ms)
  );
}
/** 只有整句時間的句子：拆成可以換行的單位，開始時整句一起亮；沒有結束時間就接到下一句。 */
function whole(lines: Line[]): Line[] {
  return lines.map((l, i) => {
    if (!lineTimed(l)) return l;
    const next =
        lines.slice(i + 1).find((x) => x.start_ms > l.start_ms && !x.background)?.start_ms ??
        l.start_ms + 5000,
      end_ms =
        l.end_ms > l.start_ms + 200
          ? l.end_ms
          : Math.max(l.start_ms + 500, Math.min(next - 50, l.start_ms + 8000));
    const tokens =
      l.tokens.length > 1
        ? l.tokens
        : unit(l.tokens[0].text).map((text): Token => ({
            ...l.tokens[0],
            text,
            ruby: null,
            roman: null,
          }));
    return {
      ...l,
      end_ms,
      tokens: tokens.map((x) => ({ ...x, start_ms: l.start_ms, end_ms: l.start_ms })),
    };
  });
}
export function prepare(raw: Chart): Prepared {
  const text = isUntimed(raw) ? raw.lines : null,
    moved = shifted(raw),
    chart = text ? { ...moved, lines: [] } : { ...moved, lines: whole(moved.lines) },
    all = chart.lines
      .filter((l) => l.tokens.length)
      .sort((a, b) => a.start_ms - b.start_ms || a.end_ms - b.end_ms),
    main = all.filter((l) => !l.background),
    back = all.filter((l) => l.background);
  const lines: PLine[] = main.map((l, index) => ({
    ...l,
    index,
    slot: 0,
    paragraph: 0,
    under: [],
    until: 0,
    lastNote: 0,
  }));
  const loose: Line[] = [];
  for (const b of back) {
    let best: PLine | null = null,
      score = 0;
    for (const l of lines) {
      const o = Math.min(b.end_ms, l.end_ms + 1500) - Math.max(b.start_ms, l.start_ms - 200);
      if (o > score) {
        score = o;
        best = l;
      }
    }
    if (best) best.under.push(b);
    else loose.push(b);
  }
  for (const b of loose)
    lines.push({ ...b, index: 0, slot: 0, paragraph: 0, under: [], until: 0, lastNote: 0 });
  lines
    .sort((a, b) => a.start_ms - b.start_ms)
    .forEach((l, i) => {
      l.index = i;
      l.until = l.under.reduce((a, u) => Math.max(a, u.end_ms), l.end_ms);
    });
  const said = chart.lines
    .filter((l) => l.spoken && !l.background)
    .map((l): [number, number] => [l.start_ms, l.end_ms]);
  const words = hasWords(moved),
    notes = chart.notes
      .filter(
        (n) =>
          n.end_ms > n.start_ms && words(n) && !(n.line != null && chart.lines[n.line]?.spoken),
      )
      .sort((a, b) => a.start_ms - b.start_ms),
    paragraphs: Paragraph[] = [];
  let end = -Infinity,
    prev = -1;
  const busy: number[] = [];
  for (const l of lines) {
    if (l.start_ms - end >= GAP_MS || !paragraphs.length) {
      paragraphs.push({
        start: l.start_ms,
        end: l.end_ms,
        first: l.index,
        last: l.index,
        low: 0,
        high: 0,
      });
      prev = -1;
      busy.length = 0;
    }
    const p = paragraphs[paragraphs.length - 1];
    end = Math.max(end, l.until);
    p.end = end;
    p.last = l.index;
    l.paragraph = paragraphs.length - 1;
    // 上下交替；重疊的句子（兩人同唱不同詞）不可共用同一列
    let s = prev === 0 ? 1 : 0;
    if ((busy[s] ?? -1) > l.start_ms)
      s = [0, 1, 2, 3].find((k) => (busy[k] ?? -1) <= l.start_ms) ?? 3;
    l.slot = s;
    busy[s] = l.end_ms;
    prev = s > 1 ? 1 : s;
  }
  for (const p of paragraphs) {
    let lo = Infinity,
      hi = -Infinity;
    for (const n of notes)
      if (n.end_ms > p.start - 500 && n.start_ms < p.end + 500) {
        lo = Math.min(lo, n.midi);
        hi = Math.max(hi, n.midi);
      }
    if (lo > hi) {
      lo = 57;
      hi = 69;
    }
    const pad = Math.max(2, (MIN_SPAN - (hi - lo)) / 2);
    p.low = lo - pad;
    p.high = hi + pad;
  }
  const ends = new Float64Array(notes.length);
  let m = 0;
  notes.forEach((n, i) => {
    m = Math.max(m, n.end_ms);
    ends[i] = m;
  });
  let overlapping = false;
  for (let i = 1; i < notes.length && !overlapping; i++)
    for (let j = i - 1; j >= Math.max(0, i - 4); j--)
      if (
        notes[j].part !== notes[i].part &&
        notes[j].end_ms > notes[i].start_ms + 60 &&
        Math.abs(notes[j].midi - notes[i].midi) > 0.5
      ) {
        overlapping = true;
        break;
      }
  const last = lines.reduce((a, l) => Math.max(a, l.end_ms), 0);
  return {
    chart,
    lines,
    notes,
    paragraphs,
    parts: [...new Set([...lines.map((l) => l.part), ...notes.map((n) => n.part)])],
    overlapping,
    rivals: rivalsOf(chart, notes),
    said,
    text,
    end: Math.max(last, m),
    ends,
  };
}

/** 這個音有沒有歌詞可唱，規則和 kara-core 的 `Chart::has_words` 相同：沒有歌詞的段落常是切碎當樂器用的人聲，不顯示也不評分。整首沒有歌詞或還沒對時就全部算有。 */
export function hasWords(c: Pick<Chart, 'lines'>): (n: Note) => boolean {
  const main = c.lines.filter((l) => !l.background),
    known = main.length > 0 && main.every((l) => l.end_ms > l.start_ms);
  return (n) =>
    !known || n.line != null || c.lines.some((l) => n.start_ms < l.end_ms && l.start_ms < n.end_ms);
}

/** 兩個音高差幾個半音，不管八度。 */
const apart = (a: number, b: number) => {
  const d = Math.abs(a - b) % 12;
  return Math.min(d, 12 - d);
};
/** 不同分部同時唱不同的音，一個人只能唱其中一句。條件和評分（kara-dsp 的 `find_rivals`）相同：重疊超過短句的 35%，而且這段時間有 25% 以上唱得不一樣；重疊較少時只看碰到的那幾個音。一起唱的句子裡，兩個人各有各的旋律時也算成兩句。 */
function rivalsOf(c: Chart, notes: Note[]): Map<Note, Rival> {
  type Voice = object;
  const out = new Map<Note, Rival>(),
    of = (n: Note) => (n.line == null ? undefined : c.lines[n.line]),
    touch: [Note, Note, number][] = [],
    lines = new Map<Voice, Note[]>(),
    pairs = new Map<Voice, Map<Voice, number>>(),
    split = new Map<Line, Map<Part, Voice>>();
  const long = notes.reduce((a, n) => Math.max(a, n.end_ms - n.start_ms), 0);
  notes.forEach((n, i) => {
    if (of(n)?.background) return;
    for (let j = i - 1; j >= 0 && notes[j].start_ms + long > n.start_ms; j--) {
      const o = notes[j],
        ms = Math.min(o.end_ms, n.end_ms) - n.start_ms;
      if (o.part !== n.part && ms >= 60 && apart(o.midi, n.midi) > 0.5 && !of(o)?.background)
        touch.push([o, n, ms]);
    }
  });
  if (!touch.length) return out;
  for (const [a, b] of touch) {
    const l = of(a);
    if (l && l === of(b)) split.set(l, new Map());
  }
  const voice = (n: Note): Voice | undefined => {
    const l = of(n),
      m = l && split.get(l);
    if (!m) return l;
    let v = m.get(n.part);
    if (!v) m.set(n.part, (v = {}));
    return v;
  };
  for (const n of notes) {
    const v = voice(n);
    if (!v || of(n)!.background) continue;
    const l = lines.get(v);
    if (l) l.push(n);
    else lines.set(v, [n]);
  }
  for (const [a, b, ms] of touch) {
    const x = voice(a),
      y = voice(b);
    if (x && y && x !== y)
      for (const [p, q] of [
        [x, y],
        [y, x],
      ]) {
        const m = pairs.get(p) ?? new Map<Voice, number>();
        m.set(q, (m.get(q) ?? 0) + ms);
        pairs.set(p, m);
      }
  }
  const range = (l: Note[]): [number, number] => [
    l[0].start_ms,
    l.reduce((a, n) => Math.max(a, n.end_ms), 0),
  ];
  for (const [l, m] of pairs)
    for (const [o, ms] of m) {
      const own = lines.get(l)!,
        other = lines.get(o)!,
        [a, b] = range(own),
        [x, y] = range(other),
        from = Math.max(a, x),
        to = Math.min(b, y),
        short = b - a <= y - x ? own : other,
        len = Math.min(b - a, y - x),
        sung = short.reduce(
          (s, n) => s + Math.max(0, Math.min(n.end_ms, to) - Math.max(n.start_ms, from)),
          0,
        );
      if (to - from >= 0.35 * len && ms >= 0.25 * sung)
        for (const n of own) {
          const r = out.get(n);
          if (r) r.others.push(other);
          else out.set(n, { own, others: [other] });
        }
    }
  for (const [a, b] of touch)
    for (const [n, o] of [
      [a, b],
      [b, a],
    ]) {
      const r = out.get(n);
      if (!r) out.set(n, { own: [n], others: [[o]] });
      else if (r.own.length === 1) r.others.push([o]);
    }
  return out;
}

/** 第一個 `a[i] > v` 的索引；a 必須遞增。 */
export function above(a: ArrayLike<number>, v: number): number {
  let lo = 0,
    hi = a.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (a[m] > v) hi = m;
    else lo = m + 1;
  }
  return lo;
}
/** 與 [from, to] 相交的音符範圍 [i, j)。範圍內可能夾雜幾個已結束的短音，繪圖時再略過。 */
export function visibleNotes(p: Prepared, from: number, to: number): [number, number] {
  const i = above(p.ends, from);
  let lo = i,
    hi = p.notes.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (p.notes[m].start_ms > to) hi = m;
    else lo = m + 1;
  }
  return [i, lo];
}
/** t 時刻（或下一個即將到來）的音符，用來決定歌聲要折到哪個八度。同時有好幾個音時，取最接近 `midi` 的。 */
export function noteNear(p: Prepared, t: number, part: Part, reach = 400, midi = NaN): Note | null {
  const [a, b] = visibleNotes(p, t - reach, t + reach);
  let best: Note | null = null,
    d = Infinity;
  for (let i = a; i < b; i++) {
    const n = p.notes[i];
    if (part !== 'all' && n.part !== 'all' && n.part !== part) continue;
    let g = t < n.start_ms ? n.start_ms - t : t >= n.end_ms ? t - n.end_ms + 1 : 0;
    /* 唱著其中一句時，句中的短停頓不改看另一句 */ if (part === 'all' && p.rivals.has(n))
      g = Math.max(0, g - 200);
    if (g < d || (g === 0 && best && apart(n.midi, midi) < apart(best.midi, midi))) {
      d = g;
      best = n;
    }
  }
  return d <= reach ? best : null;
}
export function paragraphAt(p: Prepared, t: number): Paragraph | null {
  for (const x of p.paragraphs) if (t < x.end + 600) return x;
  return p.paragraphs[p.paragraphs.length - 1] ?? null;
}
/** 正在唱的句子；沒有的話是下一句。都唱完回傳 −1。 */
export function lineAt(p: Prepared, t: number, tail = 0): number {
  for (const l of p.lines) if (t < l.end_ms + tail) return l.index;
  return -1;
}

export type Interlude = { start: number; end: number; intro: boolean };
/** 目前是否在前奏或間奏。 */
export function interlude(p: Prepared, t: number): Interlude | null {
  let end = 0;
  for (let i = 0; i < p.paragraphs.length; i++) {
    const q = p.paragraphs[i];
    if (t < q.start)
      return t >= end && q.start - end >= GAP_MS
        ? { start: end, end: q.start, intro: i === 0 }
        : null;
    if (t < q.end) return null;
    end = q.end;
  }
  return null;
}

/** 跳過後，離下一句還有多少時間準備（實際時間，不是歌曲時間）。 */
const READY_MS = 4000;
/** 唱完後等一下才能跳，尾音才評得到分。 */
const TAIL_MS = 1000;
/** 省不到這麼久就不用跳。 */
const WORTH_MS = 3000;
export type Rest = { kind: 'intro' | 'interlude' | 'outro'; /** 跳到哪裡 */ to: number };
/** 現在沒有人要唱，而且值得跳過的一段。沒有時間的歌詞分不出來，一律不跳。 */
export function skippable(p: Prepared, t: number, rate: number, duration: number): Rest | null {
  if (!p.paragraphs.length) return null;
  const i = p.paragraphs.findIndex((q) => t < q.end + TAIL_MS * rate),
    q = p.paragraphs[i];
  const rest: Rest = q
    ? { kind: i ? 'interlude' : 'intro', to: q.start - READY_MS * rate }
    : { kind: 'outro', to: duration };
  return rest.to - t >= WORTH_MS * rate ? rest : null;
}
