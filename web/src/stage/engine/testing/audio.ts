import { vi } from 'vitest';
import type { FromWorker, ToWorker } from '../analysis.worker';
import { FX_FEATURES } from '@/lib/ui/voice-fx/fx';

/** 測試用的音訊節點與麥克風。沒有聲音，只記錄開了什麼、關了什麼。 */
const param = () => ({
  value: 0,
  setTargetAtTime() {},
  setValueAtTime() {},
  cancelScheduledValues() {},
});
const node = (x: object = {}) => ({ connect() {}, disconnect() {}, gain: param(), ...x });
export const fakeContext = () =>
  ({
    currentTime: 0,
    destination: node(),
    createGain: () => node(),
    createMediaStreamSource: () => node(),
    createChannelSplitter: () => node(),
  }) as unknown as AudioContext;
export class FakeTrack {
  stopped = false;
  label = 'USB';
  onended: (() => void) | null = null;
  stop() {
    this.stopped = true;
  }
  getSettings() {
    return {};
  }
}
/** 每次 getUserMedia 都等測試呼叫 grant 或 deny 才有結果。 */
export function fakeMicrophones() {
  const asked: { grant: () => FakeTrack; deny: (name?: string) => void }[] = [],
    tracks: FakeTrack[] = [],
    listeners: (() => void)[] = [];
  vi.stubGlobal('navigator', {
    mediaDevices: {
      getUserMedia: () =>
        new Promise((yes, no) =>
          asked.push({
            grant: () => {
              const t = new FakeTrack();
              tracks.push(t);
              yes({ getTracks: () => [t], getAudioTracks: () => [t] });
              return t;
            },
            deny: (name = 'NotAllowedError') => no(Object.assign(new Error(name), { name })),
          }),
        ),
      enumerateDevices: async () => [],
      addEventListener: (_: string, f: () => void) => listeners.push(f),
      removeEventListener() {},
    },
  });
  vi.stubGlobal(
    'AudioWorkletNode',
    class {
      port = { postMessage() {} };
      connect() {}
      disconnect() {}
    },
  );
  return {
    asked,
    tracks,
    get live() {
      return tracks.filter((t) => !t.stopped);
    },
    replug: () => {
      for (const f of listeners) f();
    },
  };
}
/** 代替 `../voice`：完整處理器與簡單處理器各一種，用 kind 分辨。 */
export function fakeVoice() {
  class Fake {
    kind = 'basic';
    input = node();
    output = node();
    set() {}
    wetOnly() {}
    active() {}
    guard() {}
    song() {}
    key() {}
    marks() {}
    timing() {}
    dispose() {}
  }
  return {
    BasicVoice: Fake,
    KaraVoice: class extends Fake {
      kind = 'full';
    },
    BASIC_FX: FX_FEATURES,
    WEB_FX: FX_FEATURES,
    loadVoice: async () => null,
  };
}
export const settle = async () => {
  for (let i = 0; i < 12; i++) await Promise.resolve();
};
/** 代替評分 Worker：記錄收到的訊息，回答由測試送出。 */
export class FakeWorker {
  static last: FakeWorker;
  got: ToWorker[] = [];
  onmessage?: (e: { data: FromWorker }) => void;
  onerror?: (e: { message: string }) => void;
  constructor() {
    FakeWorker.last = this;
  }
  postMessage(m: ToWorker) {
    this.got.push(m);
  }
  terminate() {}
  say(m: FromWorker) {
    this.onmessage!({ data: m });
  }
}
