import { rounded } from '@/lib/songs/plate';

/**
 * A background with a slant cut on the left and four rounded corners. `cut` is the slant as a
 * fraction of the height. Width and height come from the layout and it redraws when they change.
 */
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
