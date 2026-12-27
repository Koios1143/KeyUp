/** 滑鼠停在下方不動多久後隱藏工具列；主機的滑鼠常被放著不管。 */
const HOLD = 4000;
/** 離開下方後保留的時間，讓不小心滑出去的人回得來。 */
const LEAVE = 180;

/** 滑鼠在畫面下方才顯示工具列，移到別處就收起來。 */
export class DockTimer {
  over = false;
  /** 回傳還要顯示的毫秒數；null 為維持原本的狀態。 */
  move(inside: boolean): number | null {
    if (!inside) return this.leave();
    this.over = true;
    return HOLD;
  }
  /** 離開下方，或整個離開畫面。 */
  leave(): number | null {
    if (!this.over) return null;
    this.over = false;
    return LEAVE;
  }
}
/** 下方多高算是要用工具列：至少蓋住工具列本身，再多留一點。 */
export const zone = (height: number, dock: number) =>
  Math.min(height * 0.5, Math.max(height * 0.18, dock + 40));
