<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import { draw, GUT, hit, layout, palette, type Hit, type Palette, type Scene } from './draw';
  import * as L from './lyrics';
  import type { Doc } from './model';
  import * as N from './notes';
  import type { Editor } from './store.svelte';
  import { clampRow, edges, midiOf, msOf, snap, stamp, xOf } from './time';

  let {
    ed,
    onedit,
    onaddline,
  }: { ed: Editor; onedit: () => void; onaddline: (ms: number) => void } = $props();
  let host = $state<HTMLDivElement>(),
    base = $state<HTMLCanvasElement>(),
    over = $state<HTMLCanvasElement>(),
    w = $state(0),
    h = $state(0),
    cursor = $state('default'),
    tip = $state.raw<{ x: number; y: number; text: string } | null>(null),
    pal = $state.raw<Palette | null>(null);
  const lay = $derived(layout(ed.doc, w, h, !ed.simple)),
    conflicts = $derived(new Set(ed.pending.map((c) => c.line_id))),
    div = $derived(ed.snap === 'off' || ed.snap === 'edge' ? 1 : Number(ed.snap));
  const scene = $derived<Scene | null>(
    pal && {
      view: ed.view,
      lay,
      doc: ed.doc,
      line: ed.line,
      toks: ed.toks,
      notes: ed.notes,
      range: ed.range,
      peaks: ed.shownPeaks,
      f0: ed.f0,
      div,
      sections: ed.song?.sections ?? [],
      conflicts,
      pal,
      labels: {
        section: (s) => t(`editor.section.${s.kind}`),
        lane: (l) =>
          l.background
            ? t('editor.lane_bg', { part: t(`editor.part.${l.part}`) })
            : t(`editor.part.${l.part}`),
      },
    },
  );
  const X = (ms: number) => GUT + xOf(ed.view, ms);

  $effect(() => {
    void skin.look.theme.colors;
    if (host) pal = palette(host);
  });
  $effect(() => {
    if (w > GUT) ed.width = w - GUT;
  });
  let fitted = false;
  $effect(() => {
    if (fitted || !h || w <= GUT) return;
    fitted = true;
    untrack(() => {
      autoRows();
      ed.setView({ ...ed.view, scale: (w - GUT) / 12000 });
    });
  });
  /** Make most notes just fit on screen. */
  function autoRows() {
    const m = ed.doc.notes.map((n) => n.midi).sort((a, b) => a - b);
    if (!m.length) return;
    const lo = m[Math.floor(m.length * 0.04)],
      hi = m[Math.floor(m.length * 0.96)],
      row = clampRow(lay.roll.h / (hi - lo + 6));
    ed.view = {
      ...ed.view,
      row: Math.min(row, 22),
      m1: (hi + lo) / 2 + lay.roll.h / Math.min(row, 22) / 2,
    };
  }
  // The bottom layer is redrawn only when content or view changes; the playhead and box selection
  // are drawn on the upper layer.
  let raf = 0,
    rafTop = 0;
  const size = (c: HTMLCanvasElement) => {
    const d = Math.min(3, devicePixelRatio || 1),
      W = Math.round(w * d),
      H = Math.round(h * d);
    if (c.width !== W || c.height !== H) {
      c.width = W;
      c.height = H;
    }
    const g = c.getContext('2d')!;
    g.setTransform(d, 0, 0, d, 0, 0);
    return g;
  };
  $effect(() => {
    const s = scene;
    if (!s || !base || !w || !h) return;
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      if (base) draw(size(base), s);
      top();
    });
  });
  $effect(() => {
    ed.player.onframe = () => {
      follow();
      top();
    };
    return () => {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(rafTop);
      ed.player.onframe = () => {};
    };
  });
  $effect(() => {
    void document.fonts.ready.then(() => {
      if (scene && base) draw(size(base), scene);
    });
  });
  function follow() {
    if (!ed.follow || !ed.player.playing || drag) return;
    const x = xOf(ed.view, ed.player.now()),
      W = w - GUT;
    if (x > W * 0.88 || x < 0)
      ed.setView({ ...ed.view, t0: ed.view.t0 + (x - W * 0.12) / ed.view.scale });
  }
  function top() {
    if (!over || !pal || !w || !h) return;
    const g = size(over);
    g.clearRect(0, 0, w, h);
    const x = X(ed.player.now());
    if (box) {
      const [a, b] = [Math.min(box.x0, box.x1), Math.min(box.y0, box.y1)];
      g.fillStyle = 'rgb(255 255 255 / .1)';
      g.strokeStyle = '#fff';
      g.fillRect(a, b, Math.abs(box.x1 - box.x0), Math.abs(box.y1 - box.y0));
      g.strokeRect(a + 0.5, b + 0.5, Math.abs(box.x1 - box.x0), Math.abs(box.y1 - box.y0));
    }
    if (guideX !== null) {
      g.fillStyle = 'rgb(255 255 255 / .7)';
      g.fillRect(Math.round(guideX), 0, 1, h);
    }
    if (x >= GUT - 1 && x <= w) {
      g.fillStyle = pal.head;
      g.fillRect(Math.round(x) - 1, 16, 2, h);
      g.beginPath();
      g.moveTo(x - 6, 12);
      g.lineTo(x + 6, 12);
      g.lineTo(x, 21);
      g.fill();
    }
  }

  // ── Pointer handling ──
  type Drag = {
    kind: string;
    x0: number;
    y0: number;
    t0: number;
    m0: number;
    moved: boolean;
    id: number;
    run: (e: PointerEvent, dx: number) => void;
    end?: () => void;
    label?: string;
    click?: () => void;
  };
  let drag: Drag | null = null,
    box: { x0: number; y0: number; x1: number; y1: number } | null = null,
    guideX: number | null = null;
  const touches = new Map<number, { x: number; y: number }>();
  let pinch: { d: number; x: number } | null = null;
  const pos = (e: { clientX: number; clientY: number }) => {
    const r = host!.getBoundingClientRect();
    return { x: ((e.clientX - r.left) * w) / r.width, y: ((e.clientY - r.top) * h) / r.height };
  };
  const reach = $derived(7 / ed.view.scale);
  const at = (x: number) => msOf(ed.view, x - GUT);
  /** Snap to the grid, words, notes and the playhead. Alt suspends snapping. */
  function snapper(skip: ReadonlySet<number>) {
    const d = ed.committed,
      near = edges(d, ed.view.t0 - 500, at(w) + 500, skip);
    return (ms: number, e: PointerEvent) => {
      const v = snap(ms, e.altKey ? 'off' : ed.snap, reach, {
        beats: d.beats_ms,
        edges: near,
        playhead: ed.player.now(),
      });
      guideX = Math.abs(v - ms) > 0.6 ? X(v) : null;
      return v;
    };
  }

  function down(e: PointerEvent) {
    host!.focus({ preventScroll: true });
    const p = pos(e);
    if (e.pointerType === 'touch') {
      touches.set(e.pointerId, p);
      if (touches.size === 2) {
        end(true);
        const [a, b] = [...touches.values()];
        pinch = { d: Math.abs(a.x - b.x) || 1, x: (a.x + b.x) / 2 };
        return;
      }
    }
    if (ed.tap || (e.button !== 0 && e.button !== 1)) return;
    host!.setPointerCapture(e.pointerId);
    e.preventDefault();
    const H = hit(
        { view: ed.view, lay, doc: ed.doc, notes: ed.notes },
        p.x,
        p.y,
        e.pointerType === 'mouse' ? 7 : 13,
      ),
      add = e.ctrlKey || e.metaKey;
    const start = (kind: string, run: Drag['run'], more: Partial<Drag> = {}) => {
      drag = {
        kind,
        x0: p.x,
        y0: p.y,
        t0: at(p.x),
        m0: midiOf(ed.view, p.y - lay.roll.y),
        moved: false,
        id: e.pointerId,
        run,
        ...more,
      };
    };
    const v0 = ed.view;
    if (
      e.button === 1 ||
      (e.pointerType === 'touch' &&
        (H.kind === 'roll' || H.kind === 'lane') &&
        ed.tool === 'select')
    ) {
      start(
        'pan',
        (ev, dx) => {
          ed.setView({
            ...v0,
            t0: v0.t0 - dx / v0.scale,
            m1: H.kind === 'roll' || e.button === 1 ? v0.m1 + (pos(ev).y - p.y) / v0.row : v0.m1,
          });
        },
        { click: () => ed.clear() },
      );
      cursor = 'grabbing';
      return;
    }
    const doc = ed.committed,
      o = doc.offset_ms;
    if (H.kind === 'ruler' || H.kind === 'wave') {
      const s = snapper(new Set()),
        a = Math.max(0, at(p.x));
      start(
        'range',
        (ev) => {
          const b = s(Math.max(0, at(pos(ev).x)), ev),
            a0 = s(a, ev);
          ed.range = Math.abs(b - a0) < 20 ? null : { a: Math.min(a0, b), b: Math.max(a0, b) };
        },
        {
          click: () => {
            ed.range = null;
            ed.player.seek(a);
          },
        },
      );
    } else if (H.kind === 'gutter') {
      ed.synth.blip(Math.round(midiOf(ed.view, p.y - lay.roll.y)), 400);
    } else if (H.kind === 'line') {
      const ids = [H.line.id],
        s = snapper(new Set(H.line.tokens.map((x) => x.id))),
        a = H.line.start_ms + o;
      ed.pickLine(H.line.id, false);
      start(
        'line',
        (ev, dx) =>
          ed.preview(L.moveLines(doc, ids, s(a + dx / ed.view.scale, ev) - a, ed.withNotes)),
        { label: t('editor.op.move_line') },
      );
    } else if (H.kind === 'token') {
      const { line, token } = H;
      if (e.shiftKey && ed.line === line.id && ed.toks.size) ed.extend(token.id);
      else if (!ed.toks.has(token.id) || add) ed.pickToken(line.id, token.id, add);
      const s = snapper(new Set([token.id]));
      if (H.edge) {
        const g = H.edge,
          a = (g === 'start' ? token.start_ms : token.end_ms) + o;
        start(
          'edge',
          (ev, dx) =>
            ed.preview(
              L.moveEdge(
                doc,
                line.id,
                token.id,
                g,
                s(a + dx / ed.view.scale, ev) - o,
                ed.ripple !== ev.shiftKey,
              ),
            ),
          { label: t('editor.op.time') },
        );
      } else {
        const a = token.start_ms + o;
        start(
          'token',
          (ev, dx) =>
            ed.preview(
              L.moveToken(
                doc,
                line.id,
                token.id,
                s(a + dx / ed.view.scale, ev) - a,
                ed.ripple !== ev.shiftKey,
              ),
            ),
          { label: t('editor.op.time') },
        );
      }
    } else if (H.kind === 'note') {
      const n = H.note;
      if (add || (e.shiftKey && !ed.notes.has(n.id))) ed.pickNotes([n.id], true);
      else if (!ed.notes.has(n.id)) ed.pickNotes([n.id]);
      if (!ed.player.playing) ed.synth.blip(n.midi);
      let heard = 0;
      const ids = ed.notes.has(n.id) ? ed.notes : new Set([n.id]),
        s = snapper(ids);
      if (H.edge) {
        const g = H.edge,
          a = (g === 'start' ? n.start_ms : n.end_ms) + o;
        start(
          'note-edge',
          (ev, dx) => ed.preview(N.resizeNote(doc, n.id, g, s(a + dx / ed.view.scale, ev) - o)),
          { label: t('editor.op.resize') },
        );
      } else {
        const a = n.start_ms + o;
        start(
          'note',
          (ev, dx) => {
            const raw = (drag!.y0 - pos(ev).y) / ed.view.row,
              dm = ev.altKey ? Math.round(raw * 10) / 10 : Math.round(raw),
              lock = ev.shiftKey && Math.abs(raw) > 0.6;
            ed.preview(
              N.moveNotes(
                doc,
                ids,
                Math.abs(dx) < 4 || lock ? 0 : s(a + dx / ed.view.scale, ev) - a,
                dm,
              ),
            );
            if (dm !== heard) {
              heard = dm;
              if (!ed.player.playing) ed.synth.blip(n.midi + dm, 160);
            }
          },
          {
            label: t('editor.op.move_note'),
            click: () => {
              if (!add && !e.shiftKey) ed.pickNotes([n.id]);
            },
          },
        );
      }
    } else if (H.kind === 'roll' && ed.tool === 'draw') {
      const s = snapper(new Set()),
        a = s(at(p.x), e) - o,
        midi = Math.round(midiOf(ed.view, p.y - lay.roll.y)),
        part = ed.current?.part ?? 'a';
      let id = 0;
      ed.synth.blip(midi);
      const make = (b: number) => {
        const r = N.addNote(doc, a, b, midi, part);
        id = r.id;
        ed.preview(r.doc);
        ed.notes = new Set([id]);
        ed.toks = new Set();
      };
      make(a + 200);
      start('draw', (ev) => make(s(at(pos(ev).x), ev) - o), { label: t('editor.op.add_note') });
      drag!.moved = true;
    } else if (H.kind === 'roll') {
      const keep = add || e.shiftKey ? ed.notes : new Set<number>();
      start(
        'box',
        (ev) => {
          const q = pos(ev);
          box = { x0: p.x, y0: p.y, x1: q.x, y1: q.y };
          const [a, b] = [at(Math.min(p.x, q.x)) - o, at(Math.max(p.x, q.x)) - o],
            [m1, m0] = [
              midiOf(ed.view, Math.min(p.y, q.y) - lay.roll.y),
              midiOf(ed.view, Math.max(p.y, q.y) - lay.roll.y),
            ];
          ed.notes = new Set([
            ...keep,
            ...ed.doc.notes
              .filter(
                (n) => n.end_ms > a && n.start_ms < b && n.midi <= m1 + 0.4 && n.midi >= m0 - 0.4,
              )
              .map((n) => n.id),
          ]);
          ed.toks = new Set();
          top();
        },
        {
          click: () => {
            if (!add) ed.clear();
            ed.player.seek(Math.max(0, at(p.x)));
          },
        },
      );
    } else if (H.kind === 'lane')
      start('none', () => {}, {
        click: () => {
          ed.clear();
          ed.player.seek(Math.max(0, at(p.x)));
        },
      });
  }
  function move(e: PointerEvent) {
    const p = pos(e);
    if (e.pointerType === 'touch' && touches.has(e.pointerId)) {
      touches.set(e.pointerId, p);
      if (pinch && touches.size === 2) {
        const [a, b] = [...touches.values()],
          d = Math.abs(a.x - b.x) || 1,
          x = (a.x + b.x) / 2;
        ed.zoom(d / pinch.d, x - GUT);
        ed.setView({ ...ed.view, t0: ed.view.t0 - (x - pinch.x) / ed.view.scale });
        pinch = { d, x };
        return;
      }
    }
    if (!drag) {
      hover(e, p);
      return;
    }
    if (drag.id !== e.pointerId) return;
    const dx = p.x - drag.x0;
    if (!drag.moved && Math.hypot(dx, p.y - drag.y0) < (e.pointerType === 'mouse' ? 3 : 7)) return;
    drag.moved = true;
    drag.run(e, dx);
    readout(p);
    top();
  }
  function hover(e: PointerEvent, p: { x: number; y: number }) {
    if (e.pointerType === 'touch') return;
    const H = hit({ view: ed.view, lay, doc: ed.doc, notes: ed.notes }, p.x, p.y);
    cursor = shape(H);
    tip = null;
  }
  const shape = (H: Hit) =>
    H.kind === 'token' || H.kind === 'note'
      ? H.edge
        ? 'ew-resize'
        : 'grab'
      : H.kind === 'line'
        ? 'grab'
        : H.kind === 'roll' && ed.tool === 'draw'
          ? 'crosshair'
          : H.kind === 'ruler' || H.kind === 'wave'
            ? 'text'
            : H.kind === 'gutter'
              ? 'pointer'
              : 'default';
  /** Show time and length while dragging. */
  function readout(p: { x: number; y: number }) {
    if (!drag || ['pan', 'box', 'none'].includes(drag.kind)) {
      tip = null;
      return;
    }
    const s =
      drag.kind === 'line' && ed.current
        ? { a: ed.current.start_ms + ed.doc.offset_ms, b: ed.current.end_ms + ed.doc.offset_ms }
        : ed.span();
    if (s)
      tip = {
        x: Math.min(w - 170, p.x + 14),
        y: Math.max(8, p.y - 38),
        text: `${stamp(s.a)}　${Math.round(s.b - s.a)} ms`,
      };
  }
  function end(cancel = false) {
    const d = drag;
    drag = null;
    box = null;
    guideX = null;
    tip = null;
    if (!d) return;
    if (cancel) ed.cancel();
    else if (!d.moved) {
      ed.cancel();
      d.click?.();
    } else if (d.label) {
      const doc: Doc = ed.doc;
      ed.cancel();
      ed.run(d.label, doc);
    }
    d.end?.();
    top();
  }
  function up(e: PointerEvent) {
    touches.delete(e.pointerId);
    if (touches.size < 2) pinch = null;
    if (drag?.id === e.pointerId) end(e.type === 'pointercancel');
  }
  function dbl(e: MouseEvent) {
    const p = pos(e),
      H = hit({ view: ed.view, lay, doc: ed.doc, notes: ed.notes }, p.x, p.y);
    if (H.kind === 'token' || H.kind === 'line') {
      if (H.kind === 'token') ed.pickToken(H.line.id, H.token.id);
      onedit();
    } else if (H.kind === 'roll' && ed.tool === 'select') {
      const d = ed.committed,
        a = snapper(new Set())(at(p.x), e as PointerEvent) - d.offset_ms,
        r = N.addNote(
          d,
          a,
          a + 250,
          Math.round(midiOf(ed.view, p.y - lay.roll.y)),
          ed.current?.part,
        );
      guideX = null;
      ed.run(t('editor.op.add_note'), r.doc);
      ed.pickNotes([r.id]);
    } else if (H.kind === 'lane') onaddline(at(p.x) - ed.doc.offset_ms);
    else if (H.kind === 'note') ed.playSelection();
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    const p = pos(e),
      k = e.deltaMode ? 24 : 1,
      dy = e.deltaY * k;
    if (e.ctrlKey || e.metaKey) ed.zoom(Math.exp(-dy * 0.0022), p.x - GUT);
    else if (e.altKey) {
      const m = midiOf(ed.view, p.y - lay.roll.y),
        row = clampRow(ed.view.row * Math.exp(-dy * 0.002));
      ed.setView({ ...ed.view, row, m1: m + (p.y - lay.roll.y) / row });
    } else if (e.shiftKey) pitch(-(dy || e.deltaX * k) / ed.view.row / 2);
    else
      ed.setView({
        ...ed.view,
        t0:
          ed.view.t0 +
          (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX * k : dy) / ed.view.scale,
      });
  }
  const pitch = (d: number) =>
    ed.setView({ ...ed.view, m1: Math.min(112, Math.max(30, ed.view.m1 + d)) });
  $effect(() => {
    const el = host;
    if (!el) return;
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  });
  export const cancelDrag = () => {
    if (!drag) return false;
    end(true);
    return true;
  };
  export const fitRows = () => autoRows();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="tl"
  bind:this={host}
  bind:clientWidth={w}
  bind:clientHeight={h}
  role="application"
  aria-label={t('editor.timeline')}
  aria-describedby="tl-help"
  tabindex="0"
  style:cursor
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={dbl}
>
  <canvas bind:this={base} style:width="{w}px" style:height="{h}px"></canvas><canvas
    bind:this={over}
    style:width="{w}px"
    style:height="{h}px"
  ></canvas>
  {#if tip}<output class="num" style:left="{tip.x}px" style:top="{tip.y}px">{tip.text}</output>{/if}
  <p id="tl-help" class="sr">{t('editor.timeline_help')}</p>
</div>

<style>
  .tl {
    position: relative;
    overflow: hidden;
    touch-action: none;
    user-select: none;
    outline: none;
    height: 100%;
  }
  canvas {
    position: absolute;
    inset: 0;
  }
  canvas + canvas {
    pointer-events: none;
  }
  .tl:focus-visible::after {
    content: '';
    position: absolute;
    inset: 0;
    border: 2px solid #fff;
    border-radius: 6px;
    pointer-events: none;
  }
  output {
    position: absolute;
    padding: 3px 10px;
    border-radius: 8px;
    background: #fff;
    color: #0b0b0d;
    font-size: 14px;
    font-weight: 700;
    pointer-events: none;
    white-space: nowrap;
  }
</style>
