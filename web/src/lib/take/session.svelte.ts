/** 成績頁與匯出畫面共用的一次演唱：同一份設定、同一個播放器。 */
import { api } from '@/lib/api';
import type { Take } from '@/lib/api/types/Take';
import type { Performance } from '@/lib/api/types';
import { TakePlayer, type PlayerState } from './player';
import { DEFAULT_VOICE, defaults, remember, restore, type Choices, type Levels, type Look, type VoiceSet } from './settings';

const tall = () => innerWidth < innerHeight && innerWidth < 760;
export class TakeSession {
  choices = $state.raw<Choices>(null!); state = $state.raw<PlayerState>({ progress: 0, ready: false, playing: false, waiting: false, error: null }); /** 每個人含音高軌跡的成績；打開匯出畫面時才取得 */ traces = $state.raw<Performance[] | null>(null); /** 音樂多長，秒；還沒載入時是 0 */ seconds = $state(0);
  readonly player: TakePlayer; readonly rate: number; private timer: ReturnType<typeof setTimeout> | undefined; private asked = false;
  constructor(readonly take: Take, readonly id: string) { this.choices = restore(take, tall()); this.player = new TakePlayer(take, id, this.choices, (s) => { this.state = s; this.seconds = this.player.seconds; }); this.rate = this.player.rate; }
  /** 沒有錄音、歌曲已經刪除時不能用，回傳 null。 */
  static async open(p: Performance): Promise<{ take: Take; session: TakeSession | null }> { const take = await api.take(p.id); return { take, session: take.song && take.voices.length ? new TakeSession(take, p.id) : null }; }
  private set(c: Choices) { this.choices = c; this.player.update(c); clearTimeout(this.timer); this.timer = setTimeout(() => remember(this.take, this.choices), 300); }
  look(x: Partial<Look>) { this.set({ ...this.choices, look: { ...this.choices.look, ...x } }); }
  levels(x: Partial<Levels>) { this.set({ ...this.choices, levels: { ...this.choices.levels, ...x } }); }
  voice(id: string): VoiceSet { return this.choices.voices[id] ?? DEFAULT_VOICE; }
  setVoice(id: string, x: Partial<VoiceSet>) { this.set({ ...this.choices, voices: { ...this.choices.voices, [id]: { ...this.voice(id), ...x } } }); }
  reset() { this.set(defaults(this.take, tall())); }
  get changed() { return JSON.stringify(this.choices) !== JSON.stringify(defaults(this.take, tall())); }
  /** 音高線需要的軌跡。拿不到時只畫目標音高。 */
  async loadTraces() { if (this.asked) return; this.asked = true; this.traces = (await Promise.all(this.take.performances.map((p) => api.performance(p.id).catch(() => null)))).filter((p) => p !== null); }
  dispose() { clearTimeout(this.timer); remember(this.take, this.choices); this.player.dispose(); }
}
