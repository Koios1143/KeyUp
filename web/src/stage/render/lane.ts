import type { Judge, Note, Part, PitchPrefs, Technique } from '@/lib/api/types';
import type { Hit, Track } from '../chart/hits';
import { paragraphAt, visibleNotes, type Prepared } from '../chart/prepare';

export type LaneOptions = { prefs: PitchPrefs; colors: Record<Part, string>; solo: boolean; stack: string; /** 把字寫在音符上 */ words: boolean; judges: Record<Judge, string>; techniques: Record<Technique, string>; scale: number };
type Flash = { part: Part; text: string; weak: boolean; at: number };
type Row = { y: number; h: number; tracks: Track[]; part: Part | null; low: number; high: number };
/** 播放位置在畫面寬度的比例。左邊留給剛唱過的部分。 */
const HEAD = 0.27, TAIL_MS = 1100;
/** 還沒唱的音的不透明度。 */
const IDLE = 0.72;
/** 柔和黑邊：由外到內疊三層 [加寬, 不透明度]。亮色畫面上從三公尺外也看得清楚，也不用費時的 shadowBlur。 */
const HALO = [[9, 0.1], [5.4, 0.16], [2.6, 0.36]] as const;

/** 音高譜。預設只有細線和代表歌聲的點。 */
export class LaneView {
  private g: CanvasRenderingContext2D; private w = 0; private h = 0; private dpr = 1; private p: Prepared | null = null; private o: LaneOptions | null = null; private rows: Row[] = []; private words = new Map<Note, string>(); private em = Infinity; private flashes: Flash[] = []; private fade: [CanvasGradient, CanvasGradient] | null = null; private blank = true; private lastT = NaN; private still = 0; private ghost: { t: number; m: number }[] = [];
  constructor(private canvas: HTMLCanvasElement) { this.g = canvas.getContext('2d')!; }
  resize(w: number, h: number, dpr: number) {
    const W = Math.round(w * dpr), H = Math.round(h * dpr); if (W === this.canvas.width && H === this.canvas.height) return; this.canvas.width = W; this.canvas.height = H; this.w = W; this.h = H; this.dpr = dpr; const e = W * 0.12, l = this.g.createLinearGradient(0, 0, e, 0), r = this.g.createLinearGradient(W - e, 0, W, 0); for (const [g, a, b] of [[l, 1, 0], [r, 0, 1]] as const) { g.addColorStop(0, `rgba(0,0,0,${a})`); g.addColorStop(1, `rgba(0,0,0,${b})`); } this.fade = [l, r];
  }
  set(p: Prepared | null, tracks: Track[], o: LaneOptions) {
    const fresh = p !== this.p; this.p = p; this.o = o; this.still = 0; if (fresh) { this.flashes = []; this.ghost = []; }
    // 兩人同時唱不同的音，或三人以上，才分成多列；否則疊在同一條比較好對照
    const split = tracks.length > 2 || (tracks.length === 2 && !!p?.overlapping), n = split ? tracks.length : 1, old = this.rows; this.rows = Array.from({ length: n }, (_, i) => ({ y: i / n, h: 1 / n, tracks: split ? [tracks[i]] : tracks, part: split ? tracks[i].scorePart : null, low: (!fresh && old[i]?.low) || 0, high: (!fresh && old[i]?.high) || 0 }));
    this.words.clear(); if (p && o.words) { const seen = new Set<string>(); for (const n of p.notes) { const k = n.line != null && n.token != null ? p.chart.lines[n.line]?.tokens[n.token] : p.lines.flatMap((l) => l.tokens).find((t) => t.start_ms <= n.start_ms + 20 && t.end_ms > n.start_ms + 20); if (!k) continue; const id = `${k.start_ms}:${k.text}`; if (seen.has(id)) continue; seen.add(id); this.words.set(n, k.text.trim()); }
      // 字的大小以「大多數字不會碰到下一個字」為準；每個字寬約有多少毫秒，取偏小的十分位數
      const all = [...this.words], room = all.flatMap(([n, s], i) => { const next = all[i + 1]?.[0]; if (!next || next.start_ms <= n.start_ms) return []; const em = [...s].reduce((a, c) => a + (c > '\u2e80' ? 1 : 0.56), 0.1); return [(next.start_ms - n.start_ms) / em]; }).sort((a, b) => a - b); this.em = room[Math.floor(room.length * 0.1)] ?? Infinity; }
  }
  /** 每句結束時的判定，或技巧名稱。 */
  flash(part: Part, text: string, weak = false) { this.flashes = [...this.flashes.filter((f) => f.part !== part || (weak && !f.weak)), { part, text, weak, at: performance.now() }]; }
  /** 練習時留在畫面上的上一遍歌聲。 */
  setGhost(points: { t: number; m: number }[]) { this.ghost = points; this.still = 0; }
  draw(t: number, dt: number) {
    const { g, p, o, w, h } = this; if (!p || !o || o.prefs.style === 'off' || !w || !p.notes.length) { if (!this.blank) { g.clearRect(0, 0, w, h); this.blank = true; } return; }
    if (t === this.lastT && !this.flashes.length) { if (++this.still > 90) return; } else this.still = 0; this.lastT = t; // 暫停時畫到穩定就停
    g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, w, h); this.blank = false; const ms = (w * (1 - HEAD)) / (Math.max(1.5, o.prefs.seconds_ahead) * 1000), x0 = w * HEAD, X = (a: number) => x0 + (a - t) * ms, u = this.dpr * o.scale, [i, j] = visibleNotes(p, t - x0 / ms - 200, t + (w - x0) / ms + 200), vis = p.notes.slice(i, j).filter((n) => X(n.end_ms) > -30);
    const para = paragraphAt(p, t); g.lineCap = g.lineJoin = 'round';
    for (const row of this.rows) {
      if (para) { const k = row.high ? 1 - Math.exp(-dt / 420) : 1; row.low += (para.low - row.low) * k; row.high += (para.high - row.high) * k; }
      const y0 = row.y * h, H = row.h * h, pad = H * (o.words ? 0.2 : 0.14), Y = (m: number) => y0 + H - pad - ((m - row.low) / (row.high - row.low)) * (H - 2 * pad), th = (o.prefs.style === 'bars' ? Math.min(15, (H / u) * 0.07) : o.words ? 6 : 5) * u, notes = row.part && row.part !== 'all' ? vis.filter((n) => n.part === row.part || n.part === 'all') : vis;
      if (o.prefs.show_grid) this.grid(p, t, X, Y, row, y0, H, u); this.notes(notes, row, X, Y, th, u);
      if (o.words) this.labels(notes, t, X, Y, th, u, H); if (this.ghost.length && row.tracks[0]) this.line(this.ghost, X, Y, o.colors[row.tracks[0].part], 2.6 * u, 0.5);
      for (const k of row.tracks) this.voice(k, t, x0, X, Y, y0, H, u);
    }
    // 兩側淡出直接在畫布上做，比 CSS mask 省
    if (this.fade) { g.globalCompositeOperation = 'destination-out'; g.fillStyle = this.fade[0]; g.fillRect(0, 0, w * 0.12, h); g.fillStyle = this.fade[1]; g.fillRect(w * 0.88, 0, w * 0.12, h); g.globalCompositeOperation = 'source-over'; } if (o.prefs.show_judge) this.judge(x0, u);
  }
  private grid(p: Prepared, t: number, X: (t: number) => number, Y: (m: number) => number, r: Row, y0: number, H: number, u: number) { const g = this.g; g.globalAlpha = 0.13; g.strokeStyle = '#fff'; g.lineWidth = Math.max(1, u * 0.75); g.beginPath(); for (let m = Math.ceil(r.low); m <= r.high; m++) if (m % 12 === 0 || m % 12 === 4 || m % 12 === 7) { const y = Math.round(Y(m)) + 0.5; g.moveTo(0, y); g.lineTo(this.w, y); } for (const b of p.chart.beats_ms) { const x = X(b); if (x > 0 && x < this.w) { g.moveTo(Math.round(x) + 0.5, y0 + H * 0.06); g.lineTo(Math.round(x) + 0.5, y0 + H * 0.94); } else if (b > t && x > this.w) break; } g.stroke(); g.globalAlpha = 1; }
  /** 在目前的路徑外圍描黑邊。w 是線本身的寬度。 */
  private halo(w: number, u: number) { const g = this.g; g.strokeStyle = '#000'; for (const [add, a] of HALO) { g.globalAlpha = a; g.lineWidth = w + add * u; g.stroke(); } g.globalAlpha = 1; }
  private notes(ns: Note[], row: Row, X: (t: number) => number, Y: (m: number) => number, th: number, u: number) {
    const g = this.g, o = this.o!, st = o.prefs.style, multi = row.tracks.length > 1, hue = (n: Note) => (o.solo || row.part ? '#fff' : n.part === 'all' ? o.colors.all : o.colors[n.part]);
    if (st === 'dots') { for (const n of ns) { const w = X(n.end_ms) - X(n.start_ms), k = Math.max(1, Math.round(w / (11 * u))), y = Y(n.midi); for (let i = 0; i < k; i++) { const at = n.start_ms + ((i + 0.5) / k) * (n.end_ms - n.start_ms); let c = 0, co = hue(n); g.fillStyle = '#000'; for (const [add, a] of HALO) { g.globalAlpha = a; g.beginPath(); g.arc(X(at), y, 2.8 * u + (add * u) / 2, 0, 7); g.fill(); } for (const tr of row.tracks) { const q = tr.hits.get(n)?.find((h) => at >= h.a - 12 && at <= h.b + 12); if (q && q.c >= c) { c = q.c; co = o.colors[tr.part]; } } g.globalAlpha = IDLE + (1 - IDLE) * c; g.fillStyle = co; g.beginPath(); g.arc(X(at), y, (2.8 + c * 1.7) * u, 0, 7); g.fill(); } } g.globalAlpha = 1; return; }
    if (st === 'curve') { // 相鄰的音連成一條平滑曲線；命中的部分用裁切重畫一次
      const runs: Note[][] = []; for (const n of ns) { const r = runs[runs.length - 1], q = r?.[r.length - 1]; if (q && n.start_ms - q.end_ms < 260 && n.part === q.part) r.push(n); else runs.push([n]); }
      const path = () => { g.beginPath(); for (const r of runs) r.forEach((n, i) => { const a = X(n.start_ms), b = X(n.end_ms), e = Math.min(13 * u, (b - a) * 0.35); if (!i) g.moveTo(a, Y(n.midi)); else g.bezierCurveTo(a - e * 0.1, Y(r[i - 1].midi), a - e * 0.1, Y(n.midi), a + e, Y(n.midi)); g.lineTo(i < r.length - 1 ? b - e : b, Y(n.midi)); }); };
      path(); this.halo(th * 0.85, u); g.globalAlpha = IDLE; g.strokeStyle = '#fff'; g.lineWidth = th * 0.85; g.stroke();
      for (const tr of [...row.tracks].reverse()) { g.save(); g.beginPath(); let any = false; for (const n of ns) for (const h of tr.hits.get(n) ?? []) if (h.c > 0.35) { g.rect(X(h.a) - 0.5, 0, X(h.b) - X(h.a) + 1, this.h); any = true; } if (any) { g.clip(); g.globalAlpha = 1; g.strokeStyle = o.colors[tr.part]; g.lineWidth = th; path(); g.stroke(); } g.restore(); } g.globalAlpha = 1; return;
    }
    const seg = (a: number, b: number, y: number, w: number) => { const l = X(a) + w / 2, r = Math.max(l + 0.01, X(b) - w / 2); g.moveTo(l, y); g.lineTo(r, y); };
    g.beginPath(); for (const n of ns) seg(n.start_ms, n.end_ms, Y(n.midi), th); this.halo(th, u);
    g.lineWidth = th; const groups = new Map<string, Note[]>(); for (const n of ns) { const c = hue(n); groups.set(c, [...(groups.get(c) ?? []), n]); } for (const [c, list] of groups) { g.globalAlpha = st === 'bars' ? IDLE * 0.78 : c === '#fff' ? IDLE : IDLE + 0.1; g.strokeStyle = c; g.beginPath(); for (const n of list) seg(n.start_ms, n.end_ms, Y(n.midi), th); g.stroke(); }
    g.globalAlpha = 1; row.tracks.forEach((tr, i) => { g.strokeStyle = o.colors[tr.part]; for (const wide of [false, true]) { g.beginPath(); let any = false; for (const n of ns) { const hits = tr.hits.get(n); if (!hits) continue; const both = multi && row.tracks.some((x) => x !== tr && x.hits.has(n)); if (both === wide) continue; const y = Y(n.midi) + (both ? (i ? 1 : -1) * th * 0.32 : 0); for (const h of merge(hits)) seg(h.a, h.b, y, both ? th * 0.55 : th); any = true; } if (any) { g.lineWidth = wide ? th : th * 0.55; g.stroke(); } } });
  }
  private labels(ns: Note[], t: number, X: (t: number) => number, Y: (m: number) => number, th: number, u: number, H: number) { const g = this.g, o = this.o!, f = Math.max(13 * u, Math.min(40 * u, H * 0.11, (X(1000) - X(0)) * (this.em / 1000))); g.font = `900 ${f}px ${o.stack}`; g.textBaseline = 'alphabetic'; g.textAlign = 'left'; g.strokeStyle = 'rgba(0,0,0,.6)'; g.lineWidth = f * 0.14; for (const n of ns) { const s = this.words.get(n); if (!s) continue; const on = t >= n.start_ms, now = on && t < n.end_ms, x = X(n.start_ms), y = Y(n.midi) - th - f * 0.22; g.globalAlpha = on && !now ? 0.5 : now ? 1 : 0.88; g.strokeText(s, x, y); g.fillStyle = now ? o.colors[o.solo ? 'a' : n.part] : '#fff'; g.fillText(s, x, y); } g.globalAlpha = 1; }
  private line(pts: { t: number; m: number }[], X: (t: number) => number, Y: (m: number) => number, color: string, width: number, alpha: number) { const g = this.g; g.globalAlpha = alpha; g.strokeStyle = color; g.lineWidth = width; g.beginPath(); let q: { t: number; m: number } | null = null; for (const a of pts) { if (Number.isNaN(a.m)) { q = null; continue; } const x = X(a.t); if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) g.lineTo(x, Y(a.m)); else g.moveTo(x, Y(a.m)); q = a; } g.stroke(); g.globalAlpha = 1; }
  private voice(k: Track, t: number, x0: number, X: (t: number) => number, Y: (m: number) => number, y0: number, H: number, u: number) {
    const g = this.g, o = this.o!, tr = k.trail, color = o.colors[k.part], keep = (y: number) => Math.max(y0 + 7 * u, Math.min(y0 + H - 7 * u, y)); let last: { t: number; m: number } | null = null; for (let i = tr.length - 1; i >= 0 && i > tr.length - 6; i--) if (!Number.isNaN(tr[i].m) && t - tr[i].t < 160 && t - tr[i].t > -400) { last = tr[i]; break; }
    if (o.prefs.show_tail) { const w = 3.4 * u; let q = null as { t: number; m: number } | null, from = tr.length; while (from > 0 && tr[from - 1].t > t - TAIL_MS) from--;
      g.beginPath(); for (let i = from; i < tr.length; i++) { const a = tr[i]; if (Number.isNaN(a.m)) { q = null; continue; } if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) g.lineTo(X(a.t), keep(Y(a.m))); else g.moveTo(X(a.t), keep(Y(a.m))); q = a; } this.halo(w, u * 0.8); q = null; g.strokeStyle = color; g.lineWidth = w; // 歌聲分四段漸淡，避免每一小段各描一次
      for (let b = 0; b < 4; b++) { g.globalAlpha = 0.34 + b * 0.2; g.beginPath(); const hi = t - TAIL_MS * (1 - (b + 1) / 4); for (; from < tr.length && tr[from].t <= hi + (b === 3 ? 1e9 : 0); from++) { const a = tr[from]; if (Number.isNaN(a.m)) { q = null; continue; } if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) { g.moveTo(X(q.t), keep(Y(q.m))); g.lineTo(X(a.t), keep(Y(a.m))); } q = a; } g.stroke(); } g.globalAlpha = 1; }
    if (last) { const y = keep(Y(last.m)), x = o.prefs.show_tail ? X(last.t) : x0; g.fillStyle = 'rgba(0,0,0,.4)'; for (const r of [11, 9]) { g.beginPath(); g.arc(x, y, r * u, 0, 7); g.fill(); } g.fillStyle = color; g.beginPath(); g.arc(x, y, 7 * u, 0, 7); g.fill(); }
  }
  private judge(x0: number, u: number) { const g = this.g, o = this.o!, now = performance.now(); this.flashes = this.flashes.filter((f) => now - f.at < 1100); if (!this.flashes.length) return; g.textAlign = 'center'; g.textBaseline = 'middle'; const strong = this.flashes.filter((f) => !f.weak); this.flashes.forEach((f) => { const k = (now - f.at) / 1100, i = strong.indexOf(f), z = (f.weak ? 15 : 19) * u; g.globalAlpha = Math.min(1, k * 9, (1 - k) * 3) * (f.weak ? 0.8 : 1); g.font = `900 ${z}px ${o.stack}`; const row = this.rows.find((r) => r.tracks.some((t) => t.part === f.part)), y = (row && this.rows.length > 1 ? row.y * this.h : 0) + z * (f.weak ? 2.2 : 0.8) - Math.min(1, k * 5) * 3 * u, x = x0 + (strong.length > 1 && this.rows.length === 1 && i >= 0 ? (i - (strong.length - 1) / 2) * 120 * u : 0); g.lineWidth = z * 0.22; g.strokeStyle = 'rgba(0,0,0,.45)'; g.strokeText(f.text, x, y); g.fillStyle = o.colors[f.part]; g.fillText(f.text, x, y); }); g.globalAlpha = 1; }
}
function merge(h: Hit[]): Hit[] { const o: Hit[] = []; for (const x of h) { if (x.c <= 0.35) continue; const l = o[o.length - 1]; if (l && x.a - l.b < 50) l.b = x.b; else o.push({ ...x }); } return o; }
