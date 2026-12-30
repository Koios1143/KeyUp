import { playback } from '../state/speaker';
import { meterLevel } from './voices';

export type MicError = 'insecure' | 'denied' | 'missing' | 'busy' | 'unsupported';
export type MicOptions = {
  deviceId?: string | null;
  /** Turn on echo cancelling when playing through speakers; it affects sound quality */
  speakers?: boolean;
};
export function micError(e: unknown): MicError {
  if (!isSecureContext) return 'insecure';
  const n = (e as Error)?.name;
  return n === 'NotAllowedError' || n === 'SecurityError'
    ? 'denied'
    : n === 'NotFoundError' || n === 'OverconstrainedError'
      ? 'missing'
      : n === 'NotReadableError' || n === 'AbortError'
        ? 'busy'
        : 'unsupported';
}
/** Capture for singing: all voice processing off, mono, lowest possible latency. */
export const constraints = ({
  deviceId,
  speakers = false,
}: MicOptions): MediaStreamConstraints => ({
  audio: {
    echoCancellation: speakers,
    noiseSuppression: false,
    autoGainControl: false,
    channelCount: 1,
    sampleRate: 48000,
    latency: { ideal: 0 },
    ...(deviceId ? { deviceId: { ideal: deviceId } } : {}),
  } as MediaTrackConstraints,
});

/** Local microphone. Switches to the default device automatically when the device is unplugged. */
export class Mic {
  stream: MediaStream | null = null;
  private meter: AnalyserNode | null = null;
  private src: MediaStreamAudioSourceNode | null = null;
  private ctx: AudioContext | null = null;
  private opts: MicOptions = {};
  private owned = false;
  private job = 0;
  /** Waiting for permission: do not switch devices automatically now */
  private asking = 0;
  private timer?: ReturnType<typeof setTimeout>;
  /**
   * The track changed (opened or device change); null means the microphone is gone. A new track is
   * always enabled, so mute it here if needed.
   */
  onchange: (t: MediaStreamTrack | null, error?: MicError) => void = () => {};
  ondevices: () => void = () => {};
  get track() {
    return this.stream?.getAudioTracks()[0] ?? null;
  }
  get deviceId() {
    return this.track?.getSettings().deviceId ?? null;
  }
  get label() {
    return this.track?.label ?? '';
  }
  /**
   * Capture latency reported by the device; most browsers report only the buffer length, so count
   * at least 10 ms.
   */
  get captureMs() {
    const s = this.track?.getSettings() as { latency?: number } | undefined;
    return Math.min(300, Math.max(10, (s?.latency ?? 0.01) * 1000));
  }
  get level() {
    return this.meter && this.track?.enabled ? meterLevel(this.meter) : 0;
  }

  /**
   * Open the microphone. If it was closed, or another was opened, while waiting for permission:
   * stop this late one and return false.
   */
  async open(o: MicOptions = this.opts): Promise<boolean> {
    if (!navigator.mediaDevices?.getUserMedia)
      throw Object.assign(new Error('getUserMedia'), {
        name: isSecureContext ? 'NotSupportedError' : 'SecurityError',
      });
    this.opts = o;
    const job = ++this.job;
    let s: MediaStream;
    this.asking++;
    playback(false);
    try {
      s = await navigator.mediaDevices.getUserMedia(constraints(o));
    } catch (e) {
      if (job !== this.job) return false;
      throw e;
    } finally {
      this.asking--;
    }
    if (job !== this.job) {
      for (const t of s.getTracks()) t.stop();
      return false;
    }
    this.adopt(s, true);
    navigator.mediaDevices.removeEventListener('devicechange', this.devices);
    navigator.mediaDevices.addEventListener('devicechange', this.devices);
    return true;
  }
  /**
   * Use a microphone stream opened elsewhere (for example by the stage engine). Closing does not
   * stop it.
   */
  adopt(s: MediaStream, owned = false) {
    this.job++;
    this.release();
    this.stream = s;
    this.owned = owned;
    const t = this.track;
    if (!t) return;
    if (owned) {
      t.contentHint = 'music';
      t.onended = () => {
        void this.recover();
      };
    }
    this.ctx ??= new AudioContext({ latencyHint: 'interactive' });
    void this.ctx.resume().catch(() => {});
    this.meter = this.ctx.createAnalyser();
    this.meter.fftSize = 512;
    this.src = this.ctx.createMediaStreamSource(s);
    this.src.connect(this.meter);
    this.onchange(t);
  }
  private async recover() {
    if (this.asking) return;
    try {
      await this.open({ ...this.opts, deviceId: null });
    } catch (e) {
      this.release();
      this.onchange(null, micError(e));
    }
  }
  private devices = () => {
    clearTimeout(this.timer);
    this.timer = setTimeout(async () => {
      this.ondevices();
      if (!this.owned || !this.stream || this.asking) return;
      const list = await navigator.mediaDevices.enumerateDevices(),
        want = this.opts.deviceId,
        now = this.deviceId,
        has = (id: string | null | undefined) =>
          !!id && list.some((d) => d.kind === 'audioinput' && d.deviceId === id);
      if (!this.stream || this.asking) return;
      // Switch back when the chosen device is reconnected; switch when the current device
      // disappears.
      if ((want && want !== now && has(want)) || (now && !has(now)))
        await this.open(has(want) ? this.opts : { ...this.opts, deviceId: null }).catch((e) => {
          this.release();
          this.onchange(null, micError(e));
        });
    }, 300);
  };
  private release() {
    this.src?.disconnect();
    this.src = null;
    this.meter = null;
    if (this.owned)
      for (const t of this.stream?.getTracks() ?? []) {
        t.onended = null;
        t.stop();
      }
    this.stream = null;
  }
  close() {
    this.job++;
    clearTimeout(this.timer);
    navigator.mediaDevices?.removeEventListener('devicechange', this.devices);
    this.release();
    void this.ctx?.close().catch(() => {});
    this.ctx = null;
    this.onchange(null);
  }
}
export async function listMics(): Promise<{ id: string; label: string }[]> {
  const l = (await navigator.mediaDevices?.enumerateDevices().catch(() => [])) ?? [];
  return l
    .filter(
      (d) =>
        d.kind === 'audioinput' &&
        d.deviceId &&
        !['default', 'communications'].includes(d.deviceId),
    )
    .map((d) => ({ id: d.deviceId, label: d.label }));
}
