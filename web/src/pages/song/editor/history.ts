/** One user operation. before/after share the unchanged parts, so it takes very little memory. */
export type Command<T, M = unknown> = {
  readonly label: string;
  readonly before: T;
  readonly after: T;
  readonly key?: string;
  at: number;
  readonly meta?: M;
};

/**
 * Undo/redo. Consecutive operations with the same key within a short time merge into one step (for
 * example holding an arrow key to nudge).
 */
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
  /** No record is kept when nothing changed; returns false. */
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
  /** End merging: the next operation is always a new step. */
  seal() {
    const c = this.past.at(-1);
    if (c) c.at = 0;
  }
}
