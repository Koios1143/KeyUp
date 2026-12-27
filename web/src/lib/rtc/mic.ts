import { meterLevel } from './voices';

export type MicError = 'insecure' | 'denied' | 'missing' | 'busy' | 'unsupported';
export type MicOptions = {
  deviceId?: string | null;
  /** 用喇叭播放時開啟回音消除，會影響音質 */ speakers?: boolean;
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
/** 唱歌用收音：關閉所有語音處理，單聲道，盡量低延遲。 */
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

/** 本機麥克風。裝置拔除時自動改用預設裝置。 */
export class Mic {
  stream: MediaStream | null = null;
  private meter: AnalyserNode | null = null;
  private src: MediaStreamAudioSourceNode | null = null;
  private ctx: AudioContext | null = null;
  private opts: MicOptions = {};
  private owned = false;
  private job = 0;
  /** 正在等授權：這時不自動換裝置 */ private asking = 0;
  private timer?: ReturnType<typeof setTimeout>;
  /** 音軌換了（開啟、裝置變更）；null 代表麥克風沒了。新的音軌一律是開的，需要靜音就在這裡關掉。 */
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
  /** 裝置回報的收音延遲；多數瀏覽器只回報緩衝長度，所以至少算 10 ms。 */
  get captureMs() {
    const s = this.track?.getSettings() as { latency?: number } | undefined;
    return Math.min(300, Math.max(10, (s?.latency ?? 0.01) * 1000));
  }
  get level() {
    return this.meter && this.track?.enabled ? meterLevel(this.meter) : 0;
  }

  /** 開啟麥克風。等待授權時已經關閉、或又開了另一支：停掉晚到的這支並回傳 false。 */
  async open(o: MicOptions = this.opts): Promise<boolean> {
    if (!navigator.mediaDevices?.getUserMedia)
      throw Object.assign(new Error('getUserMedia'), {
        name: isSecureContext ? 'NotSupportedError' : 'SecurityError',
      });
    this.opts = o;
    const job = ++this.job;
    let s: MediaStream;
    this.asking++;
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
  /** 使用別處已開啟的麥克風串流（例如舞台引擎）。關閉時不會停止它。 */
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
      // 指定的裝置接回來就切回去；目前的裝置不見了就換。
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
