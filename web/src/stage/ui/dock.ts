/**
 * How long the mouse rests at the bottom before the toolbar hides; the host's mouse is often left
 * lying there.
 */
const HOLD = 4000;
/** Grace time after leaving the bottom, so someone who slipped out by accident can get back. */
const LEAVE = 180;

/**
 * The toolbar is shown only when the mouse is at the bottom of the screen, and hidden when moved
 * elsewhere.
 */
export class DockTimer {
  over = false;
  /** Returns how many milliseconds to keep showing; null keeps the current state. */
  move(inside: boolean): number | null {
    if (!inside) return this.leave();
    this.over = true;
    return HOLD;
  }
  /** Leaving the bottom area, or leaving the screen entirely. */
  leave(): number | null {
    if (!this.over) return null;
    this.over = false;
    return LEAVE;
  }
}
/**
 * How high from the bottom counts as wanting the toolbar: at least covering the toolbar itself,
 * plus a little more.
 */
export const zone = (height: number, dock: number) =>
  Math.min(height * 0.5, Math.max(height * 0.18, dock + 40));
