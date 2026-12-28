import { api } from '../api';
import type { SoundName } from '../skin/overlay';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { skin } from './skin.svelte';

const KEY = 'kara_skin_volume',
  /** No need to sound on every row while an arrow key is held down */
  GAP_MS: Partial<Record<SoundName, number>> = { select: 45 };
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
 * Skin sound effects. The built-in look has none.
 * Not played while someone in the room is singing: speaker sound would get into the microphone and
 * cover the song. Any still playing when singing starts is stopped at once.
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
      /* Ignore */
    }
    if (this.gain) this.gain.gain.value = v * v;
  }
  private get singing() {
    return room.room?.phase === 'singing';
  }
  private open(): Out | null {
    // The browser will not play sound before the screen has been pressed. Do not create it yet;
    // wait until it can really play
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
  /**
   * Use the same output device as the stage. Only the owner can read this setting; when the host
   * plays directly, it is a system device name, which the browser cannot use.
   */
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
      /* Use the default device */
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
  /** Decode in advance so the first press plays immediately. */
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
  /** Preview while editing. */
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
    // A sound that took too long to decode no longer matches the action; singing may also have
    // started while waiting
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
  /** Stop sounds still playing when singing starts. */
  watch() {
    $effect(() => {
      if (this.singing) this.stop();
    });
  }
}
export const sound = new Sounds();
