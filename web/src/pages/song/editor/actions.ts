import { t } from '@/lib/i18n';
import type { Action } from './keys';
import * as L from './lyrics';
import * as N from './notes';
import { RATES } from './player.svelte';
import type { Editor } from './store.svelte';

export type Do = (a: Action, opts?: { big?: boolean; fine?: boolean; caret?: number }) => boolean;

/** Run an action; shared by buttons and shortcuts. Returns whether it was handled. */
export function perform(
  ed: Editor,
  a: Action,
  o: { big?: boolean; fine?: boolean; caret?: number } = {},
): boolean {
  const { doc, player } = ed,
    notes = ed.notes.size > 0,
    line = ed.current,
    tok = ed.token,
    ph = () => player.now() - doc.offset_ms;
  switch (a) {
    case 'play':
      if (ed.humming) {
        ed.stopNotes();
        return true;
      }
      player.toggle(ed.looping && ed.range ? { ...ed.range, loop: true } : null);
      return true;
    case 'play_selection':
      ed.playSelection();
      return true;
    case 'play_notes':
      void ed.playNotes();
      return true;
    case 'loop':
      ed.looping = !ed.looping;
      if (player.segment) player.segment = { ...player.segment, loop: ed.looping };
      else if (ed.looping && player.playing) {
        const s = ed.span();
        if (s) player.segment = { ...s, loop: true };
      }
      return true;
    case 'slower':
    case 'faster': {
      const i = RATES.indexOf(player.rate) + (a === 'faster' ? 1 : -1);
      if (RATES[i]) player.setRate(RATES[i]);
      return true;
    }
    case 'left':
    case 'right': {
      const d = (a === 'left' ? -1 : 1) * (o.big ? 50 : 10);
      if (notes)
        ed.run(
          t('editor.op.move_note'),
          N.moveNotes(doc, ed.notes, d, 0),
          `nudge:${[...ed.notes].join()}`,
        );
      else if (tok && line)
        ed.run(
          t('editor.op.time'),
          L.moveToken(doc, line.id, tok.id, d, ed.ripple),
          `nudge:${tok.id}`,
        );
      else
        (player.seek(player.now() + (a === 'left' ? -1 : 1) * (o.big ? 5000 : 1000)),
          ed.reveal(player.now()));
      return true;
    }
    case 'up':
    case 'down': {
      const s = a === 'up' ? 1 : -1;
      if (notes) {
        ed.run(
          t('editor.op.pitch'),
          N.transpose(doc, ed.notes, s * (o.big ? 12 : o.fine ? 0.1 : 1)),
          `pitch:${[...ed.notes].join()}`,
        );
        const n = ed.doc.notes.find((x) => ed.notes.has(x.id));
        if (n && !player.playing && !ed.humming) ed.synth.blip(n.midi);
        return true;
      }
      return step(ed, -s);
    }
    case 'prev':
    case 'next':
      return hop(ed, a === 'next' ? 1 : -1);
    case 'set_start':
    case 'set_end': {
      const e = a === 'set_start' ? 'start' : 'end';
      if (ed.notes.size === 1) {
        const [id] = ed.notes;
        return ed.run(t('editor.op.resize'), N.resizeNote(doc, id, e, ph()));
      }
      if (tok && line)
        return ed.run(t('editor.op.time'), L.moveEdge(doc, line.id, tok.id, e, ph(), ed.ripple));
      const r = ed.range,
        x = player.now();
      ed.range =
        e === 'start'
          ? { a: x, b: r && r.b > x ? r.b : Math.min(ed.duration, x + 2000) }
          : { a: r && r.a < x ? r.a : Math.max(0, x - 2000), b: x };
      return true;
    }
    case 'split':
      if (notes) {
        const s = doc.notes.filter((n) => ed.notes.has(n.id)),
          x = ph(),
          inside = s.some((n) => x > n.start_ms + 30 && x < n.end_ms - 30);
        return ed.run(
          t('editor.op.split'),
          N.splitNotes(
            doc,
            ed.notes,
            inside || s.length > 1 ? x : (s[0].start_ms + s[0].end_ms) / 2,
          ),
        );
      }
      if (tok && line) {
        const chars = [...tok.text.trimEnd()],
          at = o.caret && o.caret < chars.length ? o.caret : Math.ceil(chars.length / 2),
          x = ph(),
          inside = x > tok.start_ms + 20 && x < tok.end_ms - 20;
        return ed.run(
          t('editor.op.split'),
          L.splitToken(doc, line.id, tok.id, at, inside ? x : undefined),
        );
      }
      return false;
    case 'merge':
      if (notes) {
        const first = doc.notes.find((n) => ed.notes.has(n.id));
        if (ed.notes.size < 2) return false;
        const ok = ed.run(t('editor.op.merge'), N.mergeNotes(doc, ed.notes));
        if (first) ed.pickNotes([first.id]);
        return ok;
      }
      if (line && tok) {
        const n = line.tokens[line.tokens.indexOf(tok) + 1];
        if (!n) return false;
        ed.run(t('editor.op.merge'), L.mergeTokens(doc, line.id, [tok.id, n.id]));
        ed.pickToken(line.id, tok.id);
        return true;
      }
      if (line && ed.toks.size > 1) {
        const f = line.tokens.find((x) => ed.toks.has(x.id))!;
        ed.run(t('editor.op.merge'), L.mergeTokens(doc, line.id, ed.toks));
        ed.pickToken(line.id, f.id);
        return true;
      }
      return line ? ed.run(t('editor.op.merge_line'), L.mergeLines(doc, line.id)) : false;
    case 'split_line':
      if (!line || !tok) return false;
      if (!ed.run(t('editor.op.split_line'), L.splitLine(doc, line.id, tok.id))) return false;
      {
        const l = ed.doc.lines.find((x) => x.tokens.some((k) => k.id === tok.id));
        if (l) ed.pickToken(l.id, tok.id);
      }
      return true;
    case 'delete':
      if (notes) return ed.run(t('editor.op.delete_note'), N.deleteNotes(doc, ed.notes));
      if (line && ed.toks.size)
        return ed.run(t('editor.op.delete_word'), L.deleteTokens(doc, line.id, ed.toks));
      return false;
    case 'snap_f0':
      return notes && ed.run(t('editor.op.snap_f0'), N.snapToF0(doc, ed.notes, ed.f0));
    case 'octave':
      return notes && ed.run(t('editor.op.octave'), N.fixOctave(doc, ed.notes, ed.f0));
    case 'assign':
      if (!notes) return false;
      return ed.run(
        t('editor.op.assign'),
        tok && line ? N.assign(doc, ed.notes, line.id, tok.id) : N.autoAssign(doc, ed.notes),
      );
    case 'ripple':
      ed.ripple = !ed.ripple;
      return true;
    case 'follow':
      ed.follow = !ed.follow;
      return true;
    case 'select_tool':
      ed.tool = 'select';
      return true;
    case 'draw_tool':
      ed.tool = 'draw';
      return true;
    case 'zoom_in':
      ed.zoom(1.35);
      return true;
    case 'zoom_out':
      ed.zoom(1 / 1.35);
      return true;
    case 'fit':
      ed.fitSelection();
      return true;
    case 'undo':
      ed.undo();
      return true;
    case 'redo':
      ed.redo();
      return true;
    case 'save':
      void ed.save();
      return true;
    case 'select_all':
      if (line && ed.toks.size) ed.toks = new Set(line.tokens.map((x) => x.id));
      else
        ed.pickNotes(
          (ed.range
            ? doc.notes.filter(
                (n) =>
                  n.end_ms + doc.offset_ms > ed.range!.a &&
                  n.start_ms + doc.offset_ms < ed.range!.b,
              )
            : doc.notes
          ).map((n) => n.id),
        );
      return true;
    case 'tap':
      ed.startTap();
      return true;
    case 'escape':
      if (ed.notes.size || ed.toks.size || ed.range) {
        ed.clear();
        return true;
      }
      return false;
    default:
      return false;
  }
}
function step(ed: Editor, d: number) {
  const i = ed.doc.lines.findIndex((l) => l.id === ed.line),
    l = ed.doc.lines[i < 0 ? 0 : i + d];
  if (l) {
    ed.pickLine(l.id);
    if (!ed.player.playing) ed.player.seek(Math.max(0, l.start_ms + ed.doc.offset_ms));
  }
  return true;
}
/** Previous or next word (or note), crossing lines. */
function hop(ed: Editor, d: number) {
  const { doc } = ed;
  if (ed.notes.size) {
    const list = doc.notes,
      i = list.findIndex((n) => ed.notes.has(n.id)),
      n = list[i + d];
    if (n) {
      ed.pickNotes([n.id]);
      ed.reveal();
      if (!ed.player.playing) ed.synth.blip(n.midi);
    }
    return true;
  }
  const line = ed.current ?? doc.lines[0];
  if (!line) return true;
  const at = line.tokens.findIndex((x) => ed.toks.has(x.id));
  let l = line,
    k = at < 0 ? (d > 0 ? 0 : line.tokens.length - 1) : at + d;
  if (k < 0 || k >= l.tokens.length) {
    const n = doc.lines[doc.lines.indexOf(line) + d];
    if (!n?.tokens.length) return true;
    l = n;
    k = d > 0 ? 0 : n.tokens.length - 1;
  }
  if (l.tokens[k]) {
    ed.pickToken(l.id, l.tokens[k].id);
    ed.reveal();
  }
  return true;
}
