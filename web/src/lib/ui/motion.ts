import type { Motion } from '../api/types/Motion';
export type { Motion };
const quiet =
  typeof matchMedia === 'undefined' ? null : matchMedia('(prefers-reduced-motion: reduce)');
/** 目前的動態效果。full 全部；calm 只留短淡入，沒有節拍與視差；off 沒有動態。系統要求減少動態時一律是 off。 */
export const motion = (): Motion => {
  const c = document.documentElement.classList;
  return quiet?.matches || c.contains('reduce-motion')
    ? 'off'
    : c.contains('calm-motion')
      ? 'calm'
      : 'full';
};
/** 捲動方式：系統或外觀設定要求減少動態時直接跳到位置（CSS 管不到 JS 指定的平滑捲動）。 */
export const glide = (): ScrollBehavior => (motion() === 'off' ? 'instant' : 'smooth');

const EASE = 'cubic-bezier(.22, 1, .36, 1)';
/**
 * 換頁時帶著封面與歌名走：複製的畫面淡入到最上層，蓋住換頁與載入的過程，下一頁送出 `event` 後移到同名的位置再消失。
 * 目的地用 CSS 的 `view-transition-name` 標示（`within` 底下）。不接收點按，最多等 `wait` 毫秒；不是「完整」動態時直接換頁。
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
        // 目的地的版面可能還在變動，移動途中跟著修正。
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

/** 舞台各階段（準備、演唱、成績）之間的進出：新的稍微放大到定位，舊的縮小淡出。兩者會重疊一小段時間。 */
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
/** 浮出與收回的工具列。收回到一半又需要時，從目前的位置回來。 */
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
/** 換頁方向：往導覽列右邊或往裡面走是 1，往左或往外是 -1，進出舞台是 0。 */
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
/** 換頁：舊頁面淡出、新頁面從前進的方向滑進來。導覽列不動。瀏覽器不支援或關閉動態時直接換。 */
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
  // 視窗被蓋住時瀏覽器不繪製，轉場會一直等下去。換頁不能跟著等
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
