/** 格狀清單的排序計算。順序由左到右、由上到下。 */
export type Cell = { cols: number; /** 含間距 */ w: number; h: number };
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
/** 從第 `from` 格移動 dx、dy 之後，離哪一格最近。 */
export function target(from: number, dx: number, dy: number, n: number, c: Cell) {
  const p = at(from, c),
    col = Math.max(0, Math.min(c.cols - 1, Math.round((p.x + dx) / c.w))),
    row = Math.max(0, Math.round((p.y + dy) / c.h));
  return Math.min(n - 1, row * c.cols + col);
}
/** 拖曳中，第 `i` 格暫時顯示在哪一格。 */
export const shown = (i: number, from: number, to: number) =>
  i === from ? to : from < i && i <= to ? i - 1 : to <= i && i < from ? i + 1 : i;
/** 方向鍵移到哪一格；不能移動時回傳原位。 */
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
