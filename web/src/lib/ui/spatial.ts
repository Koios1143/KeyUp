/**
 * Focus movement for arrow keys and gamepads: find the nearest control in that direction within the
 * area.
 */
export type Box = { left: number; top: number; right: number; bottom: number };
export type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';

/**
 * Returns the best index, or -1 if none. Vertical movement is judged mainly by vertical distance;
 * horizontal offset only breaks ties within a row.
 */
export function nearest(from: Box, list: Box[], dir: Dir): number {
  let best = -1,
    cost = Infinity;
  const vertical = dir === 'ArrowUp' || dir === 'ArrowDown';
  list.forEach((b, i) => {
    const gap =
      dir === 'ArrowDown'
        ? b.top - from.bottom
        : dir === 'ArrowUp'
          ? from.top - b.bottom
          : dir === 'ArrowRight'
            ? b.left - from.right
            : from.left - b.right;
    if (gap < -4) return;
    const over = vertical
      ? Math.min(b.right, from.right) - Math.max(b.left, from.left)
      : Math.min(b.bottom, from.bottom) - Math.max(b.top, from.top);
    // Left and right move only within the same row.
    if (!vertical && over <= 0) return;
    const off = Math.abs(
      (vertical
        ? b.left + b.right - from.left - from.right
        : b.top + b.bottom - from.top - from.bottom) / 2,
    );
    const c = Math.max(0, gap) * (vertical ? 4 : 1) + (over > 0 ? off * 0.05 : off);
    if (c < cost) {
      cost = c;
      best = i;
    }
  });
  return best;
}

const CONTROLS =
  'button:not(:disabled), a[href], input:not(:disabled), select:not(:disabled), [tabindex="0"]';
const box = (e: Element) => {
  const el = e.matches('input.sr') ? (e.closest('label') ?? e) : e;
  return el.getBoundingClientRect();
};

/**
 * Attached to window keydown. While a dialog is open, movement stays inside the topmost dialog;
 * native browser input operations are unaffected.
 */
export function spatial(root: () => HTMLElement | undefined) {
  return (e: KeyboardEvent) => {
    if (e.defaultPrevented || e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    const dialogs = document.querySelectorAll<HTMLDialogElement>('dialog[open]'),
      top = dialogs[dialogs.length - 1],
      own = root(),
      scope: HTMLElement | undefined = top ?? own;
    if (!scope || (top && own && !top.contains(own) && !own.contains(top))) return;
    // Events sent by a gamepad do not trigger a dialog's native close.
    if (e.key === 'Escape' && !e.isTrusted && top) {
      e.preventDefault();
      top.close();
      return;
    }
    if (!e.key.startsWith('Arrow')) return;
    const dir = e.key as Dir,
      side = dir === 'ArrowLeft' || dir === 'ArrowRight',
      at = document.activeElement as HTMLElement | null,
      inside = !!at && at !== scope && scope.contains(at);
    if (inside && /^(INPUT|TEXTAREA|SELECT)$/.test(at.tagName)) {
      const kind = (at as HTMLInputElement).type;
      if (kind === 'textarea' || kind.startsWith('select')) return;
      if (side && kind === 'range') {
        if (!e.isTrusted) {
          const r = at as HTMLInputElement;
          if (dir === 'ArrowRight') r.stepUp();
          else r.stepDown();
          r.dispatchEvent(new Event('input', { bubbles: true }));
          r.dispatchEvent(new Event('change', { bubbles: true }));
        }
        return;
      }
      if (side && kind === 'radio' && e.isTrusted) return;
      if (side && kind !== 'checkbox' && kind !== 'radio') return;
    }
    const list = [...scope.querySelectorAll<HTMLElement>(CONTROLS)].filter(
        (x) => x !== at && x.getClientRects().length && !x.closest('[inert]'),
      ),
      boxes = list.map(box);
    const next = inside
      ? list[nearest(box(at), boxes, dir)]
      : dir === 'ArrowDown'
        ? (list.find((_, i) => boxes[i].top >= 0) ?? list[0])
        : undefined;
    if (!next) return;
    e.preventDefault();
    next.focus({ preventScroll: true });
    if (next instanceof HTMLInputElement && next.type === 'radio' && side) next.click();
    const b = box(next);
    if (b.top < 90 || b.bottom > innerHeight - 110) next.scrollIntoView({ block: 'center' });
  };
}
