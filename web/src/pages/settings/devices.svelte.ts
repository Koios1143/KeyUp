import { api, type AudioDevice } from '@/lib/api';

export type Dev = {
  id: string;
  name: string;
  input: boolean;
  channels: number;
  host: string;
  isDefault: boolean;
  rates: number[];
};
export type MicAccess = 'unknown' | 'granted' | 'denied' | 'insecure';
const LOCAL = ['localhost', '127.0.0.1', '[::1]'];
const simplify = (s: string) =>
  s
    .toLowerCase()
    .replace(/^(default|預設|communications|通訊)\s*-\s*/, '')
    .replace(/\([0-9a-f]{4}:[0-9a-f]{4}\)/g, '')
    .replace(/[^\p{L}\p{N}]+/gu, '');

/** 主機（原生）或這個瀏覽器的音訊裝置。 */
class Devices {
  list = $state.raw<Dev[]>([]);
  native = $state(false);
  loading = $state(true);
  failed = $state(false);
  access = $state<MicAccess>('unknown');
  private web = $state.raw<MediaDeviceInfo[]>([]);
  readonly onHost = LOCAL.includes(location.hostname);
  get inputs() {
    return this.list.filter((d) => d.input);
  }
  get outputs() {
    return this.list.filter((d) => !d.input);
  }
  async load(native: boolean) {
    this.native = native;
    this.loading = true;
    this.failed = false;
    await this.readBrowser();
    if (native) {
      try {
        this.list = (await api.audioDevices()).map((d: AudioDevice) => ({
          id: d.id,
          name: d.name,
          input: d.input,
          channels: d.channels,
          host: d.host,
          isDefault: d.is_default,
          rates: d.sample_rates,
        }));
      } catch {
        this.list = [];
        this.failed = true;
      }
    }
    this.loading = false;
  }
  private async readBrowser() {
    if (!window.isSecureContext || !navigator.mediaDevices) {
      this.access = 'insecure';
      if (!this.native) this.list = [];
      return;
    }
    const all = await navigator.mediaDevices.enumerateDevices().catch(() => []);
    this.web = all.filter((d) => d.label && d.kind !== 'videoinput');
    if (all.some((d) => d.kind === 'audioinput' && d.label)) this.access = 'granted';
    if (!this.native)
      this.list = this.web
        .filter((d) => d.deviceId !== 'communications')
        .map((d) => ({
          id: d.deviceId,
          name: d.label,
          input: d.kind === 'audioinput',
          channels: 1,
          host: '',
          isDefault: d.deviceId === 'default',
          rates: [],
        }));
  }
  /** 換了音訊引擎後，用名稱找回同一個裝置；找不到就用預設的。 */
  match(name: string, input: boolean): Dev | undefined {
    const l = this.list.filter((d) => d.input === input),
      n = simplify(name);
    return (
      l.find((d) => {
        const m = simplify(d.name);
        return m && n && (m.includes(n) || n.includes(m));
      }) ??
      l.find((d) => d.isDefault) ??
      l[0]
    );
  }
  /** 請瀏覽器授權麥克風，成功後重新列出裝置。 */
  async allow() {
    try {
      const s = await navigator.mediaDevices.getUserMedia({ audio: true });
      this.access = 'granted';
      await this.readBrowser();
      s.getTracks().forEach((x) => x.stop());
    } catch (e) {
      this.access = (e as Error).name === 'NotAllowedError' ? 'denied' : this.access;
      if (this.access !== 'denied') this.failed = !this.native;
    }
  }
  /** 這支麥克風在瀏覽器裡的裝置 id，用來顯示音量。原生裝置只有在主機上開啟網頁時才對得到。 */
  webId(id: string | null | undefined): string | null {
    if (!this.native) return id && this.list.some((d) => d.id === id) ? id : null;
    if (!this.onHost) return null;
    const d = this.list.find((x) => x.id === id);
    if (!d) return null;
    const n = simplify(d.name);
    return (
      this.web.find(
        (w) =>
          w.kind === 'audioinput' &&
          (simplify(w.label).includes(n) || n.includes(simplify(w.label))),
      )?.deviceId ?? null
    );
  }
}
export const devices = new Devices();
