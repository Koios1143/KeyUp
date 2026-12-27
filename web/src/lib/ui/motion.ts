import type { Motion } from '../api/types/Motion';
export type { Motion };
const quiet =
  typeof matchMedia === 'undefined' ? null : matchMedia('(prefers-reduced-motion: reduce)');
/**
 * Current motion level. full: everything; calm: only short fade-ins, no beat effects or parallax;
 * off: no motion. Always off when the system asks to reduce motion.
 */
export const motion = (): Motion => {
  const c = document.documentElement.classList;
  return quiet?.matches || c.contains('reduce-motion')
    ? 'off'
    : c.contains('calm-motion')
      ? 'calm'
      : 'full';
};
/**
 * Scroll behavior: jump straight to the position when the system or appearance settings ask to
 * reduce motion (CSS cannot control smooth scrolling requested by JS).
 */
export const glide = (): ScrollBehavior => (motion() === 'off' ? 'instant' : 'smooth');

const EASE = 'cubic-bezier(.22, 1, .36, 1)';
/**
 * Carry the cover and title across a page change: a clone fades in on the top layer, covering the
 * change and loading, then after the next page sends `event` it moves to the element of the same
 * name and disappears.
 * The destination is marked with CSS `view-transition-name` (under `within`). It takes no clicks
 * and waits at most `wait` milliseconds; without "full" motion the page changes directly.
 */
export function carry(
  marks: Record<string, HTMLElement | null | undefined>,
  backdrop: Element | null | undefined,
  go: () => void,
  event: string,
  within: string,
  wait = 2500,
) {
  if (motion() !== 'full') return go();
  const root = document.createElement('div'),
    shade = document.createElement('div'),
    full = 'position:absolute;inset:0;',
    under = document.createElement('div');
  under.style.cssText = full;
  root.className = 'carry';
  root.setAttribute('aria-hidden', 'true');
  root.style.cssText = 'position:fixed;inset:0;z-index:70;overflow:hidden;pointer-events:none';
  if (backdrop) {
    const b = backdrop.cloneNode(true) as HTMLElement;
    for (const x of [b, ...b.querySelectorAll<HTMLElement>('*')]) x.style.animation = 'none';
    under.append(b);
  }
  shade.style.cssText = `${full}background:rgb(6 6 7 / .6)`;
  under.append(shade);
  root.append(under);
  const items = Object.entries(marks).flatMap(([name, el]) => {
    if (!el?.isConnected) return [];
    const r = el.getBoundingClientRect(),
      c = el.cloneNode(true) as HTMLElement,
      size = parseFloat(getComputedStyle(el).fontSize);
    c.style.cssText += `;position:absolute;box-sizing:border-box;margin:0;left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px;transform-origin:0 0`;
    root.append(c);
    return [{ name, el: c, r, size }];
  });
  document.body.append(root);
  under.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 180, easing: 'ease-out' });
  setTimeout(go, 170);
  const land = () => {
      clearTimeout(id);
      removeEventListener(event, land);
      const to = [...document.querySelectorAll<HTMLElement>(`${within} *`)],
        ms = 520;
      for (const i of items) {
        const target = to.find(
          (x) => getComputedStyle(x).getPropertyValue('view-transition-name') === i.name,
        );
        if (!target) {
          i.el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 200, fill: 'forwards' });
          continue;
        }
        const end = () => {
          const b = target.getBoundingClientRect(),
            k = i.name.endsWith('cover')
              ? b.width / i.r.width
              : parseFloat(getComputedStyle(target).fontSize) / i.size;
          return `translate(${b.left - i.r.left}px, ${b.top - i.r.top}px) scale(${k})`;
        };
        let at = end();
        const move = i.el.animate([{ transform: 'none' }, { transform: at }], {
          duration: ms,
          easing: EASE,
          fill: 'forwards',
        });
        // The destination layout may still be changing, so correct along the way.
        const follow = () => {
          if (!root.isConnected) return;
          const x = end();
          if (x !== at) {
            at = x;
            (move.effect as KeyframeEffect).setKeyframes([{ transform: 'none' }, { transform: x }]);
          }
          requestAnimationFrame(follow);
        };
        requestAnimationFrame(follow);
        i.el.animate([{ opacity: 1 }, { opacity: 1, offset: 0.75 }, { opacity: 0 }], {
          duration: ms,
          fill: 'forwards',
        });
        target.animate(
          [
            { opacity: 0 },
            { opacity: 0, offset: 0.7 },
            { opacity: 1, offset: 0.8 },
            { opacity: 1 },
          ],
          { duration: ms },
        );
      }
      for (const x of root.children)
        if (!items.some((i) => i.el === x))
          x.animate([{ opacity: 1 }, { opacity: 0 }], {
            duration: 420,
            easing: 'ease-out',
            fill: 'forwards',
          });
      setTimeout(() => root.remove(), ms);
    },
    id = setTimeout(land, wait);
  addEventListener(event, land);
}

/**
 * Transitions between stage phases (preparing, singing, result): the new one scales up slightly
 * into place while the old one shrinks and fades out. The two overlap briefly.
 */
export function stageIn(
  _: Element,
  { from = 0.94, delay = 120 }: { from?: number; delay?: number } = {},
) {
  const m = motion();
  return m === 'off'
    ? { duration: 0 }
    : {
        delay,
        duration: 520,
        css: (k: number) => {
          const e = 1 - (1 - k) ** 5;
          return `opacity:${Math.min(1, k * 2.4)};${m === 'full' ? `scale:${from + (1 - from) * e}` : ''}`;
        },
      };
}
/**
 * A toolbar that rises and retracts. If needed again halfway through retracting, it returns from
 * its current position.
 */
export function rise(_: Element) {
  const m = motion();
  return m === 'off'
    ? { duration: 0 }
    : {
        duration: 200,
        css: (k: number) =>
          `opacity:${k};${k < 1 ? 'pointer-events:none;' : ''}${m === 'full' ? `transform:translateY(${(1 - k) ** 2 * 16}px)` : ''}`,
      };
}
export function stageOut(_: Element, { to = 0.9 }: { to?: number } = {}) {
  const m = motion();
  return m === 'off'
    ? { duration: 0 }
    : {
        duration: 300,
        css: (k: number) => {
          const e = 1 - k ** 5;
          return `opacity:${k};pointer-events:none;${m === 'full' ? `scale:${1 - (1 - to) * e}` : ''}`;
        },
      };
}

const TABS = ['/', '/playlists', '/queue', '/import', '/remote', '/room', '/settings', '/me'],
  tab = (p: string) =>
    TABS.findLastIndex((t) => (t === '/' ? p === '/' || p.startsWith('/songs') : p.startsWith(t)));
/**
 * Page change direction: 1 for moving right in the navigation bar or going deeper, -1 for left or
 * outward, 0 for entering or leaving the stage.
 */
export function heading(from: string, to: string): -1 | 0 | 1 {
  if (from === '/stage' || to === '/stage') return 0;
  const a = tab(from),
    b = tab(to);
  return a !== b
    ? b > a
      ? 1
      : -1
    : to.split('/').filter(Boolean).length < from.split('/').filter(Boolean).length
      ? -1
      : 1;
}
/**
 * Page change: the old page fades out and the new one slides in from the direction of travel. The
 * navigation bar stays. Switches directly when the browser does not support it or motion is off.
 */
export function turn(from: string, to: string, swap: () => Promise<void>) {
  const d = document as Document & {
    startViewTransition?: (f: () => Promise<void>) => {
      skipTransition: () => void;
      finished: Promise<void>;
      ready: Promise<void>;
      updateCallbackDone: Promise<void>;
    };
  };
  if (!d.startViewTransition || document.hidden || motion() === 'off') return void swap();
  const h = heading(from, to),
    root = document.documentElement;
  root.dataset.turn = h === 0 ? 'stage' : h > 0 ? 'on' : 'back';
  let done: Promise<void> | undefined;
  const once = () => (done ??= swap()),
    v = d.startViewTransition(once),
    quiet = () => {};
  // While the window is covered the browser does not paint and the transition waits forever. The
  // page change must not wait with it
  setTimeout(() => {
    if (!done) {
      void once();
      v.skipTransition();
    }
  }, 300);
  v.ready.catch(quiet);
  v.updateCallbackDone.catch(quiet);
  v.finished.catch(quiet);
}
