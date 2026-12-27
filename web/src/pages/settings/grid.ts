/** Sorting calculations for grid lists. The order is left to right, top to bottom. */
export type Cell = { cols: number; /** Including the gap */ w: number; h: number };
export const moved = <T>(list: T[], from: number, to: number): T[] => {
  const o = [...list],
    [x] = o.splice(from, 1);
  o.splice(to, 0, x);
  return o;
};
export const at = (i: number, c: Cell) => ({
  x: (i % c.cols) * c.w,
  y: Math.floor(i / c.cols) * c.h,
});
/** Which cell is nearest after moving by dx, dy from cell `from`. */
export function target(from: number, dx: number, dy: number, n: number, c: Cell) {
  const p = at(from, c),
    col = Math.max(0, Math.min(c.cols - 1, Math.round((p.x + dx) / c.w))),
    row = Math.max(0, Math.round((p.y + dy) / c.h));
  return Math.min(n - 1, row * c.cols + col);
}
/** The cell where item `i` is temporarily shown during a drag. */
export const shown = (i: number, from: number, to: number) =>
  i === from ? to : from < i && i <= to ? i - 1 : to <= i && i < from ? i + 1 : i;
/** The cell an arrow key moves to; returns the current one when it cannot move. */
export function step(key: string, i: number, n: number, cols: number) {
  const last = Math.floor((n - 1) / cols),
    row = Math.floor(i / cols);
  const to =
    key === 'ArrowLeft'
      ? i - 1
      : key === 'ArrowRight'
        ? i + 1
        : key === 'ArrowUp'
          ? i - cols
          : key === 'ArrowDown'
            ? row < last
              ? Math.min(n - 1, i + cols)
              : i
            : key === 'Home'
              ? 0
              : key === 'End'
                ? n - 1
                : i;
  return to < 0 || to >= n ? i : to;
}
