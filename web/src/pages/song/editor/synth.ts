import { firstVisible, longest } from './time';
import type { ENote } from './model';

/**
 * Simple guide tones: preview a note when it is clicked, or sound along with the pitch guide during
 * playback.
 */
export class Synth {
  private ctx: AudioContext | null = null;
  private out: GainNode | null = null;
  private timer = 0;
  private upto = 0;
  private voice: { osc: OscillatorNode; gain: GainNode } | null = null;
  /**
   * Overall volume of this playback; fades out on stop or seek so that long notes do not keep
   * sounding
   */
  private bus: GainNode | null = null;
  private open() {
    if (!this.ctx) {
      this.ctx = new AudioContext();
      this.out = this.ctx.createGain();
      this.out.gain.value = 0.22;
      this.out.connect(this.ctx.destination);
    }
    if (this.ctx.state === 'suspended') void this.ctx.resume();
    return this.ctx;
  }
  private tone(midi: number, at: number, sec: number, to: AudioNode = this.out!) {
    const c = this.open(),
      osc = c.createOscillator(),
      gain = c.createGain();
    osc.type = 'triangle';
    osc.frequency.value = 440 * 2 ** ((midi - 69) / 12);
    gain.gain.setValueAtTime(0, at);
    gain.gain.linearRampToValueAtTime(1, at + 0.012);
    gain.gain.setValueAtTime(1, Math.max(at + 0.012, at + sec - 0.04));
    gain.gain.linearRampToValueAtTime(0, at + Math.max(0.05, sec));
    osc.connect(gain).connect(to);
    osc.start(at);
    osc.stop(at + Math.max(0.05, sec) + 0.02);
    return { osc, gain };
  }
  /**
   * Wait for the audio device to start running; the first time takes a moment, and starting early
   * would delay the first note.
   */
  async wake() {
    const c = this.open();
    await Promise.race([c.resume().catch(() => {}), new Promise((r) => setTimeout(r, 1000))]);
    const t = c.currentTime;
    for (let i = 0; i < 25 && c.currentTime === t; i++) await new Promise((r) => setTimeout(r, 10));
  }
  /** Preview one note; the previous one stops immediately. */
  blip(midi: number, ms = 260) {
    const c = this.open();
    this.cut();
    this.voice = this.tone(midi, c.currentTime + 0.005, ms / 1000);
  }
  private cut() {
    const v = this.voice,
      c = this.ctx;
    this.voice = null;
    if (v && c) {
      v.gain.gain.cancelScheduledValues(c.currentTime);
      v.gain.gain.setTargetAtTime(0, c.currentTime, 0.008);
    }
  }
  private hush() {
    const b = this.bus,
      c = this.ctx;
    this.bus = null;
    if (b && c) {
      b.gain.setTargetAtTime(0, c.currentTime, 0.012);
      setTimeout(() => b.disconnect(), 120);
    }
  }
  private line() {
    if (!this.bus) {
      this.bus = this.ctx!.createGain();
      this.bus.connect(this.out!);
    }
    return this.bus;
  }
  /** Schedule upcoming notes during playback. `now` returns original song time. */
  start(
    notes: () => { list: readonly ENote[]; offset: number },
    now: () => number,
    rate: () => number,
  ) {
    this.stop();
    this.upto = now();
    let prev = this.upto;
    const tick = () => {
      const c = this.open(),
        t = now(),
        { list, offset } = notes(),
        r = rate(),
        end = t + 140 * r;
      if (t < prev - 30 || t > this.upto + 400) {
        this.upto = t;
        this.hush();
      }
      prev = t;
      for (let i = firstVisible(list, this.upto - offset, longest(list)); i < list.length; i++) {
        const s = list[i].start_ms + offset;
        if (s >= end) break;
        if (s >= this.upto)
          this.tone(
            list[i].midi,
            c.currentTime + Math.max(0, (s - t) / r / 1000),
            (list[i].end_ms - list[i].start_ms) / r / 1000,
            this.line(),
          );
      }
      this.upto = Math.max(this.upto, end);
    };
    tick();
    this.timer = window.setInterval(tick, 40);
  }
  stop() {
    clearInterval(this.timer);
    this.timer = 0;
    this.hush();
  }
  dispose() {
    this.stop();
    void this.ctx?.close();
    this.ctx = null;
  }
}
