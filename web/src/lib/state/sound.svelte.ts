import { api } from '../api';
import type { SoundName } from '../skin/overlay';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { skin } from './skin.svelte';

const KEY = 'kara_skin_volume',
  /** 按住方向鍵時不必每一列都響 */ GAP_MS: Partial<Record<SoundName, number>> = { select: 45 };
function saved() {
  try {
    const v = parseFloat(localStorage.getItem(KEY) ?? '');
    return Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0.6;
  } catch {
    return 0.6;
  }
}
type Out = AudioContext & { setSinkId?(id: string): Promise<void> };

/**
 * skin 的音效。內建的外觀沒有音效。
 * 房間裡有人在唱時不播放：喇叭的聲音會進到麥克風，也會蓋過歌。開唱時還在響的馬上收掉。
 */
class Sounds {
  volume = $state(saved());
  private ctx: Out | null = null;
  private gain: GainNode | null = null;
  private bank = new Map<string, Promise<AudioBuffer | null>>();
  private playing = new Set<{ src: AudioBufferSourceNode; g: GainNode }>();
  private last = new Map<SoundName, number>();
  setVolume(v: number) {
    this.volume = v;
    try {
      localStorage.setItem(KEY, String(v));
    } catch {
      /* 略 */
    }
    if (this.gain) this.gain.gain.value = v * v;
  }
  private get singing() {
    return room.room?.phase === 'singing';
  }
  private open(): Out | null {
    // 還沒按過畫面時瀏覽器不讓聲音播放。先不建立，等到真的可以播
    if (!this.ctx) {
      if (navigator.userActivation && !navigator.userActivation.hasBeenActive) return null;
      try {
        this.ctx = new AudioContext({ latencyHint: 'interactive' }) as Out;
      } catch {
        return null;
      }
      this.gain = this.ctx.createGain();
      this.gain.gain.value = this.volume ** 2;
      this.gain.connect(this.ctx.destination);
      void this.route();
    }
    if (this.ctx.state === 'suspended') void this.ctx.resume().catch(() => {});
    return this.ctx;
  }
  /** 和舞台用同一個輸出裝置。只有擁有者讀得到這個設定；主機直接播放時，那是系統的裝置名稱，瀏覽器用不了。 */
  private async route() {
    if (!session.isOwner || !this.ctx?.setSinkId) return;
    try {
      const a = (await api.settings()).audio;
      if (
        a?.output_device &&
        (a.engine === 'browser' || (a.engine === 'auto' && !session.info?.native_audio))
      )
        await this.ctx.setSinkId(a.output_device);
    } catch {
      /* 用預設的裝置 */
    }
  }
  private load(url: string) {
    let b = this.bank.get(url);
    if (b) return b;
    const ctx = this.ctx!;
    b = fetch(url, { credentials: 'same-origin' })
      .then(async (r) => (r.ok ? await ctx.decodeAudioData(await r.arrayBuffer()) : null))
      .catch(() => null);
    this.bank.set(url, b);
    if (this.bank.size > 24) this.bank.delete(this.bank.keys().next().value!);
    return b;
  }
  /** 先解碼，第一次按下時就能馬上播。 */
  warm() {
    if (this.volume > 0 && this.ctx)
      for (const u of Object.values(skin.look.draw.sounds)) void this.load(u);
  }
  play(name: SoundName) {
    const url = skin.look.draw.sounds[name];
    if (!url || this.volume <= 0 || this.singing || document.hidden) return;
    const now = performance.now();
    if (now - (this.last.get(name) ?? -Infinity) < (GAP_MS[name] ?? 0)) return;
    this.last.set(name, now);
    void this.start(url, now);
  }
  /** 編輯時試聽。 */
  async try(url: string) {
    this.stop();
    await this.start(url, performance.now());
  }
  private async start(url: string, asked: number) {
    const ctx = this.open();
    if (!ctx) return;
    const first = this.bank.size === 0,
      b = await this.load(url);
    if (first) this.warm();
    // 解碼太久才好的聲音已經對不上動作；等待時也可能開唱了
    if (!b || this.singing || performance.now() - asked > 600) return;
    const src = ctx.createBufferSource(),
      g = ctx.createGain();
    src.buffer = b;
    src.connect(g).connect(this.gain!);
    const one = { src, g };
    this.playing.add(one);
    src.onended = () => {
      this.playing.delete(one);
      g.disconnect();
    };
    src.start();
  }
  stop() {
    const t = this.ctx?.currentTime ?? 0;
    for (const { src, g } of this.playing) {
      g.gain.setTargetAtTime(0, t, 0.02);
      src.stop(t + 0.12);
    }
  }
  /** 開唱時收掉還在響的聲音。 */
  watch() {
    $effect(() => {
      if (this.singing) this.stop();
    });
  }
}
export const sound = new Sounds();
