/**
 * Editor shortcuts. Matched by physical key, so they also work with Zhuyin or other input methods
 * active.
 */
export type Action =
  | 'play'
  | 'play_selection'
  | 'play_notes'
  | 'loop'
  | 'slower'
  | 'faster'
  | 'left'
  | 'right'
  | 'up'
  | 'down'
  | 'prev'
  | 'next'
  | 'set_start'
  | 'set_end'
  | 'edit'
  | 'split'
  | 'merge'
  | 'delete'
  | 'split_line'
  | 'select_tool'
  | 'draw_tool'
  | 'snap_f0'
  | 'octave'
  | 'assign'
  | 'ripple'
  | 'tap'
  | 'follow'
  | 'zoom_in'
  | 'zoom_out'
  | 'fit'
  | 'undo'
  | 'redo'
  | 'save'
  | 'select_all'
  | 'help'
  | 'escape';
type K = Pick<KeyboardEvent, 'code' | 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>;
const PLAIN: Record<string, Action> = {
  Space: 'play',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
  Comma: 'prev',
  Period: 'next',
  BracketLeft: 'set_start',
  BracketRight: 'set_end',
  Enter: 'edit',
  NumpadEnter: 'edit',
  KeyS: 'split',
  KeyM: 'merge',
  Delete: 'delete',
  Backspace: 'delete',
  KeyN: 'split_line',
  KeyV: 'select_tool',
  KeyB: 'draw_tool',
  KeyF: 'snap_f0',
  KeyO: 'octave',
  KeyA: 'assign',
  KeyR: 'ripple',
  KeyT: 'tap',
  KeyG: 'follow',
  KeyL: 'loop',
  KeyP: 'play_notes',
  Equal: 'zoom_in',
  NumpadAdd: 'zoom_in',
  Minus: 'zoom_out',
  NumpadSubtract: 'zoom_out',
  Digit0: 'fit',
  Escape: 'escape',
  F1: 'help',
};
const SHIFT: Record<string, Action> = {
  Space: 'play_selection',
  Comma: 'slower',
  Period: 'faster',
  Slash: 'help',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
  Equal: 'zoom_in',
};
const CTRL: Record<string, Action> = {
  KeyZ: 'undo',
  KeyY: 'redo',
  KeyS: 'save',
  KeyA: 'select_all',
};
export function action(e: K): Action | null {
  if (e.ctrlKey || e.metaKey)
    return e.altKey
      ? null
      : e.shiftKey
        ? e.code === 'KeyZ'
          ? 'redo'
          : null
        : (CTRL[e.code] ?? null);
  if (e.altKey)
    return e.code === 'ArrowLeft' || e.code === 'ArrowRight'
      ? null
      : e.code === 'ArrowUp'
        ? 'up'
        : e.code === 'ArrowDown'
          ? 'down'
          : null;
  // Gamepads and some remotes send only key, without code.
  const code = e.code || ({ ' ': 'Space' }[e.key] ?? e.key);
  return (e.shiftKey ? SHIFT[code] : PLAIN[code]) ?? null;
}
/** Content of the help page: group, keys, text id. */
export const SHEET = [
  {
    group: 'play',
    rows: [
      [['Space'], 'play'],
      [['Shift', 'Space'], 'play_selection'],
      [['L'], 'loop'],
      [['Shift', '< / >'], 'rate'],
      [['G'], 'follow'],
    ],
  },
  {
    group: 'select',
    rows: [
      [[', / .'], 'next'],
      [['↑ / ↓'], 'updown'],
      [['← / →'], 'nudge'],
      [['Shift', '← / →'], 'nudge_big'],
      [['Shift', '↑ / ↓'], 'octave_step'],
      [['[ / ]'], 'set_edge'],
    ],
  },
  {
    group: 'edit',
    rows: [
      [['Enter'], 'edit'],
      [['S'], 'split'],
      [['M'], 'merge'],
      [['N'], 'split_line'],
      [['Delete'], 'delete'],
      [['T'], 'tap'],
      [['R'], 'ripple'],
    ],
  },
  {
    group: 'note',
    rows: [
      [['V / B'], 'tools'],
      [['P'], 'play_notes'],
      [['F'], 'snap_f0'],
      [['O'], 'octave'],
      [['A'], 'assign'],
    ],
  },
  {
    group: 'view',
    rows: [
      [['+ / −'], 'zoom'],
      [['0'], 'fit'],
      [['Ctrl', '{wheel}'], 'zoom_wheel'],
      [['Shift', '{wheel}'], 'pitch_wheel'],
      [['Alt', '{drag}'], 'no_snap'],
    ],
  },
  {
    group: 'file',
    rows: [
      [['Ctrl', 'Z'], 'undo'],
      [['Ctrl', 'Shift', 'Z'], 'redo'],
      [['Ctrl', 'S'], 'save'],
      [['Ctrl', 'A'], 'select_all'],
      [['Shift', '?'], 'help'],
    ],
  },
] as const;
