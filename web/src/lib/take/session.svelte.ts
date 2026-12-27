/**
 * One performance shared by the result page and the export screen: the same settings and the same
 * player.
 */
import { api } from '@/lib/api';
import type { Take } from '@/lib/api/types/Take';
import type { Performance } from '@/lib/api/types';
import { TakePlayer, type PlayerState } from './player';
import type { Range } from './range';
import {
  DEFAULT_VOICE,
  defaults,
  formOf,
  remember,
  restore,
  type Choices,
  type Kind,
  type Levels,
  type Look,
  type VoiceSet,
} from './settings';

const sorted = (c: Choices) =>
  [c.look, c.forms, c.levels, c.voices, c.fade, c.format, c.still].map((x) =>
    typeof x === 'object' ? Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1)) : x,
  );
export class TakeSession {
  choices = $state.raw<Choices>(null!);
  state = $state.raw<PlayerState>({
    progress: 0,
    ready: false,
    playing: false,
    waiting: false,
    error: null,
  });
  /** Each person's results with pitch traces; fetched only when the export screen is opened */
  traces = $state.raw<Performance[] | null>(null);
  /** Length of the music in seconds; 0 before loading */
  seconds = $state(0);
  readonly player: TakePlayer;
  readonly rate: number;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private asked = false;
  constructor(
    readonly take: Take,
    readonly id: string,
  ) {
    this.choices = restore(take);
    this.player = new TakePlayer(take, id, this.choices, (s) => {
      this.state = s;
      this.seconds = this.player.seconds;
    });
    this.rate = this.player.rate;
  }
  /** Unusable without a recording or when the song has been deleted; returns null. */
  static async open(p: Performance): Promise<{ take: Take; session: TakeSession | null }> {
    const take = await api.take(p.id);
    return { take, session: take.song && take.voices.length ? new TakeSession(take, p.id) : null };
  }
  private set(c: Choices) {
    this.choices = c;
    this.player.update(c);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => remember(this.take, this.choices), 300);
  }
  /** Change the output kind: shape, ending, lyrics position and range are each remembered. */
  kind(kind: Kind) {
    const c = this.choices;
    this.set({ ...c, kind, look: { ...c.look, ...formOf(kind, c.forms) } });
  }
  look(x: Partial<Look>) {
    const c = this.choices,
      look = { ...c.look, ...x },
      { shape, end, place } = look;
    this.set({
      ...c,
      look,
      forms: { ...c.forms, [c.kind === 'clip' ? 'clip' : 'song']: { shape, end, place } },
    });
  }
  /** null is the whole song. */
  range(r: Range | null) {
    this.set({ ...this.choices, ranges: { ...this.choices.ranges, [this.choices.kind]: r } });
  }
  choose(x: Partial<Pick<Choices, 'fade' | 'format' | 'still'>>) {
    this.set({ ...this.choices, ...x });
  }
  levels(x: Partial<Levels>) {
    this.set({ ...this.choices, levels: { ...this.choices.levels, ...x } });
  }
  voice(id: string): VoiceSet {
    return this.choices.voices[id] ?? DEFAULT_VOICE;
  }
  setVoice(id: string, x: Partial<VoiceSet>) {
    this.set({
      ...this.choices,
      voices: { ...this.choices.voices, [id]: { ...this.voice(id), ...x } },
    });
  }
  /** Reset look and sound; the chosen output and range are kept. */
  private get plain(): Choices {
    const { kind, ranges } = this.choices;
    return { ...defaults(this.take, kind), ranges };
  }
  reset() {
    this.set(this.plain);
  }
  get changed() {
    return JSON.stringify(sorted(this.choices)) !== JSON.stringify(sorted(this.plain));
  }
  /**
   * Traces needed for the pitch guide. If they cannot be fetched, only the target pitch is drawn.
   */
  async loadTraces() {
    if (this.asked) return;
    this.asked = true;
    this.traces = (
      await Promise.all(this.take.performances.map((p) => api.performance(p.id).catch(() => null)))
    ).filter((p) => p !== null);
  }
  dispose() {
    clearTimeout(this.timer);
    remember(this.take, this.choices);
    this.player.dispose();
  }
}
