import type { Profile } from '@/lib/api/types';
import type { ReactionId } from '@/lib/rtc/reactions';

/** An emoji floating upward. x, size, sway and tilt are random values for drawing. */
export interface Float {
  n: number;
  id: ReactionId;
  /** 0–1, as a fraction of the screen width */
  x: number;
  size: number;
  sway: number;
  tilt: number;
  ms: number;
  /** When one person taps repeatedly, only the first carries the name */
  who: Profile | null;
}
/** The big effect for when many people press the same one together. */
export interface Burst {
  n: number;
  id: ReactionId;
  count: number;
  people: Profile[];
  side: -1 | 1;
  until: number;
}

/** Presses within this long count together */
const WINDOW = 2600;
export const FLOAT_MAX = 30,
  BURST_MS = 3400;
/** Six presses by two or more people, or 14 by one person, enlarges the effect. */
export const enough = (presses: number, people: number) => presses >= (people > 1 ? 6 : 14);

/** Reactions sent by others. Only tracks what to draw, not how it moves. */
export class Reactions {
  floats = $state.raw<Float[]>([]);
  burst = $state.raw<Burst | null>(null);
  private n = 0;
  private recent: { id: ReactionId; from: string; who: Profile | null; at: number }[] = [];
  private named = new Map<string, number>();
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private side: -1 | 1 = 1;
  private rested = new Map<ReactionId, number>();
  constructor(private readonly random: () => number = Math.random) {}

  /** `big`: the host allows big effects */
  add(id: ReactionId, from: string, who: Profile | null, big = true, now = performance.now()) {
    const r = this.random;
    this.recent = [...this.recent.filter((x) => now - x.at < WINDOW), { id, from, who, at: now }];
    if (this.floats.length < FLOAT_MAX) {
      // Everything from the same person comes out of the same side, so it is clear who sent it.
      const left = [...from].reduce((a, c) => a + c.charCodeAt(0), 0) % 2 === 0,
        k = 0.025 + r() * 0.125,
        first = now - (this.named.get(from) ?? -1e9) > 1800;
      this.named.set(from, now);
      const f: Float = {
        n: ++this.n,
        id,
        x: left ? k : 1 - k,
        size: 0.85 + r() * 0.4,
        sway: (r() - 0.5) * 2,
        tilt: (r() - 0.5) * 24,
        ms: 3300 + r() * 900,
        who: first ? who : null,
      };
      this.floats = [...this.floats, f];
      this.after(f.ms, () => {
        this.floats = this.floats.filter((x) => x.n !== f.n);
      });
    }
    const same = this.recent.filter((x) => x.id === id),
      people = [...new Map(same.map((x) => [x.from, x.who])).values()].filter((x) => x !== null);
    if (this.burst?.id === id) {
      const b = this.burst;
      this.burst = {
        ...b,
        count: b.count + 1,
        people: [...new Map([...b.people, ...people].map((p) => [p.id, p])).values()],
        until: Math.min(b.until + 260, now + BURST_MS),
      };
    } else if (
      big &&
      !this.burst &&
      now >= (this.rested.get(id) ?? 0) &&
      enough(same.length, new Set(same.map((x) => x.from)).size)
    ) {
      this.side = this.side === 1 ? -1 : 1;
      this.burst = {
        n: ++this.n,
        id,
        count: same.length,
        people,
        side: this.side,
        until: now + BURST_MS,
      };
      this.watch(now);
    }
  }
  /** Remove the effect when its time is up; the same kind plays again only after a few seconds. */
  private watch(now: number) {
    const b = this.burst;
    if (!b) return;
    const left = b.until - now;
    if (left <= 0) {
      this.burst = null;
      this.rested.set(b.id, now + 2500);
      this.recent = this.recent.filter((x) => x.id !== b.id);
      return;
    }
    this.after(left, () => this.watch(now + left));
  }
  private after(ms: number, f: () => void) {
    const id = setTimeout(() => {
      this.timers.delete(id);
      f();
    }, ms);
    this.timers.add(id);
  }
  clear() {
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    this.floats = [];
    this.burst = null;
    this.recent = [];
  }
}
