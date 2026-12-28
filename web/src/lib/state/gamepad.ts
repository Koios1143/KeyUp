/**
 * Turn gamepad buttons into keyboard events so all pages share one set of controls. D-pad / left
 * stick = directions, A = Enter, B = Escape, X = Shift+Enter, Y = /, View = F8 (queue).
 */
const MAP: Record<number, [string, boolean?]> = {
  0: ['Enter'],
  1: ['Escape'],
  2: ['Enter', true],
  3: ['/'],
  4: ['PageUp'],
  5: ['PageDown'],
  8: ['F8'],
  9: [' '],
  12: ['ArrowUp'],
  13: ['ArrowDown'],
  14: ['ArrowLeft'],
  15: ['ArrowRight'],
};
export function startGamepad() {
  const held = new Map<string, number>();
  let raf = 0;
  const fire = (key: string, shiftKey = false) => {
    const el = document.activeElement ?? document.body;
    const ok = el.dispatchEvent(
      new KeyboardEvent('keydown', { key, shiftKey, bubbles: true, cancelable: true }),
    );
    if (ok && key === 'Enter' && el instanceof HTMLElement && el !== document.body) el.click();
  };
  const tick = (now: number) => {
    let any = false;
    for (const g of navigator.getGamepads()) {
      if (!g) continue;
      any = true;
      const down = new Map<string, [string, boolean?]>();
      g.buttons.forEach((b, i) => {
        if (b.pressed && MAP[i]) down.set(`${g.index}:${MAP[i].join()}`, MAP[i]);
      });
      const [x = 0, y = 0] = g.axes;
      if (Math.abs(y) > 0.55) down.set(`${g.index}:y`, [y < 0 ? 'ArrowUp' : 'ArrowDown']);
      else if (Math.abs(x) > 0.55) down.set(`${g.index}:x`, [x < 0 ? 'ArrowLeft' : 'ArrowRight']);
      for (const [id, k] of down) {
        const next = held.get(id);
        if (next === undefined) {
          fire(...k);
          held.set(id, now + 380);
        } else if (now >= next && k[0].startsWith('Arrow')) {
          fire(...k);
          held.set(id, now + 70);
        }
      }
      for (const id of [...held.keys()])
        if (id.startsWith(`${g.index}:`) && !down.has(id)) held.delete(id);
    }
    raf = any ? requestAnimationFrame(tick) : 0;
  };
  const go = () => {
    if (!raf) raf = requestAnimationFrame(tick);
  };
  addEventListener('gamepadconnected', go);
  go();
}
