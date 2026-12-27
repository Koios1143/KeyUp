import { rounded } from '@/lib/songs/plate';

/** 左邊斜一刀、四角圓的底。`cut` 是斜邊佔高度的比例。寬高由版面決定，改變時重畫。 */
export const slab =
  (cut = 0.196) =>
  (el: HTMLElement) => {
    const draw = () => {
      const w = el.clientWidth,
        h = el.clientHeight;
      if (w && h)
        el.style.clipPath = `path('${rounded(
          [
            [h * cut, 0],
            [w, 0],
            [w, h],
            [0, h],
          ],
          Math.min(10, h * 0.11),
        )}')`;
    };
    const o = new ResizeObserver(draw);
    o.observe(el);
    draw();
    return () => o.disconnect();
  };
