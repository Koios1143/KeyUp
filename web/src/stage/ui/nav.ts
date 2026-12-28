/** Focus movement shared by remotes, gamepads and arrow keys. */
export type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';
export const isDir = (k: string): k is Dir => /^Arrow(Up|Down|Left|Right)$/.test(k);
const PICK =
  'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), [tabindex="0"]';
export type Rect = { left: number; right: number; top: number; bottom: number };
/**
 * The nearest rectangle in the given direction. Those overlapping in the same row (or column) come
 * first.
 */
export function nearest(from: Rect, list: Rect[], dir: Dir): number {
  const x = dir === 'ArrowLeft' || dir === 'ArrowRight',
    s = dir === 'ArrowLeft' || dir === 'ArrowUp' ? -1 : 1,
    mid = (r: Rect) => (x ? (r.left + r.right) / 2 : (r.top + r.bottom) / 2),
    side = (r: Rect) => (x ? (r.top + r.bottom) / 2 : (r.left + r.right) / 2);
  let best = -1,
    cost = Infinity;
  list.forEach((r, i) => {
    const ahead = (mid(r) - mid(from)) * s;
    if (ahead < 4) return;
    const [a0, a1, b0, b1] = x
        ? [from.top, from.bottom, r.top, r.bottom]
        : [from.left, from.right, r.left, r.right],
      over = Math.min(a1, b1) - Math.max(a0, b0);
    if (x && over <= 0) return;
    const c =
      ahead + (over > 0 ? 0 : -over * 3) + (over > 0 ? Math.abs(side(r) - side(from)) * 0.15 : 0);
    if (c < cost) {
      cost = c;
      best = i;
    }
  });
  return best;
}
export function focusables(root: ParentNode) {
  return [...root.querySelectorAll<HTMLElement>(PICK)].filter(
    (e) => e.offsetParent !== null || e.getClientRects().length > 0,
  );
}
/**
 * Left and right keys change a slider's value. Gamepads send synthetic events, which the browser
 * does not handle itself.
 */
export function nudge(el: EventTarget | null, dir: Dir): boolean {
  if (
    !(el instanceof HTMLInputElement) ||
    el.type !== 'range' ||
    dir === 'ArrowUp' ||
    dir === 'ArrowDown'
  )
    return false;
  const min = +el.min,
    max = +el.max,
    step = Math.max(+el.step || 0, (max - min) / 40);
  const v = Math.min(max, Math.max(min, +el.value + (dir === 'ArrowLeft' ? -step : step)));
  if (v !== +el.value) {
    el.value = String(v);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }
  return true;
}
export function move(root: ParentNode, dir: Dir): boolean {
  const list = focusables(root),
    at = document.activeElement as HTMLElement | null;
  if (!list.length) return false;
  if (!at || !list.includes(at)) {
    (list.find((e) => e.dataset.primary !== undefined) ?? list[0]).focus();
    return true;
  }
  const rest = list.filter((e) => e !== at),
    i = nearest(
      at.getBoundingClientRect(),
      rest.map((e) => (e.closest('label') ?? e).getBoundingClientRect()),
      dir,
    );
  if (i < 0) return false;
  rest[i].focus();
  rest[i].scrollIntoView({ block: 'nearest' });
  return true;
}
