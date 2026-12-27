/** 成績頁與匯出畫面共用的一次演唱：同一份設定、同一個播放器。 */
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
  /** 每個人含音高軌跡的成績；打開匯出畫面時才取得 */ traces = $state.raw<Performance[] | null>(
    null,
  );
  /** 音樂多長，秒；還沒載入時是 0 */ seconds = $state(0);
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
  /** 沒有錄音、歌曲已經刪除時不能用，回傳 null。 */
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
  /** 換成品：形狀、結尾、歌詞位置與範圍各自記得。 */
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
  /** null 是整首。 */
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
  /** 重設外觀與聲音；選好的成品與範圍留著。 */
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
  /** 音高線需要的軌跡。拿不到時只畫目標音高。 */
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
