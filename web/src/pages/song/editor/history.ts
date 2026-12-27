/** 一次使用者操作。before／after 共用沒改到的部分，佔用很少。 */
export type Command<T, M = unknown> = {
  readonly label: string;
  readonly before: T;
  readonly after: T;
  readonly key?: string;
  at: number;
  readonly meta?: M;
};

/** 復原／重做。同一個 key 在短時間內連續發生時併成一步（例如按住方向鍵微調）。 */
export class History<T, M = unknown> {
  private past: Command<T, M>[] = [];
  private future: Command<T, M>[] = [];
  constructor(
    public present: T,
    private limit = 500,
    private merge_ms = 900,
  ) {}
  get canUndo() {
    return this.past.length > 0;
  }
  get canRedo() {
    return this.future.length > 0;
  }
  get depth() {
    return this.past.length;
  }
  get undoLabel() {
    return this.past.at(-1)?.label;
  }
  get redoLabel() {
    return this.future.at(-1)?.label;
  }
  /** 沒有改變時不留紀錄，回傳 false。 */
  push(label: string, after: T, opts: { key?: string; at?: number; meta?: M } = {}): boolean {
    if (after === this.present) return false;
    const at = opts.at ?? Date.now(),
      top = this.past.at(-1);
    if (
      top &&
      opts.key &&
      top.key === opts.key &&
      !this.future.length &&
      at - top.at < this.merge_ms
    )
      this.past[this.past.length - 1] = { ...top, after, at };
    else {
      this.past.push({ label, before: this.present, after, key: opts.key, at, meta: opts.meta });
      if (this.past.length > this.limit) this.past.shift();
    }
    this.future = [];
    this.present = after;
    return true;
  }
  undo(): Command<T, M> | null {
    const c = this.past.pop();
    if (!c) return null;
    this.future.push(c);
    this.present = c.before;
    return c;
  }
  redo(): Command<T, M> | null {
    const c = this.future.pop();
    if (!c) return null;
    this.past.push(c);
    this.present = c.after;
    c.at = 0;
    return c;
  }
  /** 結束合併：下一次操作一定是新的一步。 */
  seal() {
    const c = this.past.at(-1);
    if (c) c.at = 0;
  }
}
