import { BASE } from '../api/client';
import { INITIAL, type PhoneMicError, type PhoneMicState } from './link';
import type { ToWorker } from './mic.worker';
import MicWorker from './mic.worker?worker';
import tapUrl from './tap.worklet?worker&url';

export type { PhoneMicError, PhoneMicPhase, PhoneMicState } from './link';
export type PhoneMicLink = { close(): void };
export type PhoneMicOptions = {
  /** 由呼叫者開啟與停止 */ stream: MediaStream;
  /** `/ws?client=` 使用的重連碼，主機以它認出是誰 */ client: string;
  onstate: (s: PhoneMicState) => void;
};

/** 手機回報的收音延遲。多數瀏覽器只回報緩衝長度，所以至少算 10 ms。 */
const captureMs = (s: MediaStream) => {
  const l = (s.getAudioTracks()[0]?.getSettings() as { latency?: number } | undefined)?.latency;
  return Math.min(300, Math.max(10, (l ?? 0.01) * 1000));
};
function source(stream: MediaStream): [AudioContext, MediaStreamAudioSourceNode] {
  const make = (o: AudioContextOptions) => {
    const c = new AudioContext(o);
    try {
      return [c, c.createMediaStreamSource(stream)] as [AudioContext, MediaStreamAudioSourceNode];
    } catch (e) {
      void c.close().catch(() => {});
      throw e;
    }
  };
  // Firefox 不接受與麥克風不同的取樣率。
  try {
    return make({ latencyHint: 'interactive', sampleRate: 48_000 });
  } catch {
    return make({ latencyHint: 'interactive' });
  }
}

/** 把麥克風聲音直接送到使用原生音訊的主機。只能用在本機房間；瀏覽器播放與線上房間走 WebRTC。 */
export function openPhoneMic({ stream, client, onstate }: PhoneMicOptions): PhoneMicLink {
  let last = INITIAL,
    done = false,
    ctx: AudioContext | null = null,
    worker: Worker | null = null,
    tap: AudioWorkletNode | null = null;
  const emit = (s: PhoneMicState) => {
    if (done && s.phase !== 'closed') return;
    last = s;
    onstate(s);
  };
  const wake = () => {
    if (!document.hidden && ctx && ctx.state !== 'running' && ctx.state !== 'closed')
      void ctx.resume().catch(() => {});
  };
  const stop = () => {
    done = true;
    document.removeEventListener('visibilitychange', wake);
    tap?.port.postMessage(null);
    tap?.disconnect();
    if (ctx) {
      ctx.onstatechange = null;
      void ctx.close().catch(() => {});
    }
    const w = worker;
    worker = null;
    if (w) {
      w.postMessage({ type: 'close' } satisfies ToWorker);
      setTimeout(() => w.terminate(), 500);
    }
  };
  const fail = (error: PhoneMicError) => {
    if (done) return;
    stop();
    emit({ ...last, phase: 'closed', error });
  };
  const start = async () => {
    if (
      !isSecureContext ||
      typeof AudioWorkletNode === 'undefined' ||
      !stream.getAudioTracks().length
    )
      return fail('unsupported');
    try {
      const [c, src] = source(stream);
      ctx = c;
      if (c.sampleRate > 48_000) return fail('unsupported');
      await c.audioWorklet.addModule(tapUrl);
      if (done) return;
      const url = new URL(`${BASE}/mic`, location.href);
      url.protocol = url.protocol.replace('http', 'ws');
      url.searchParams.set('client', client);
      const pipe = new MessageChannel(),
        w = (worker = new MicWorker());
      w.onmessage = (e: MessageEvent<PhoneMicState>) => {
        if (done) return;
        if (e.data.phase === 'closed') stop();
        emit(e.data);
      };
      w.onerror = () => fail('unsupported');
      w.postMessage(
        {
          type: 'open',
          url: url.href,
          rate: c.sampleRate,
          captureMs: captureMs(stream),
          port: pipe.port2,
        } satisfies ToWorker,
        [pipe.port2],
      );
      // 輸出保持無聲；接到輸出端是為了讓所有瀏覽器都持續執行它。
      tap = new AudioWorkletNode(c, 'phone-mic-tap');
      tap.port.postMessage(pipe.port1, [pipe.port1]);
      src.connect(tap).connect(c.destination);
      c.onstatechange = wake;
      document.addEventListener('visibilitychange', wake);
      wake();
    } catch (e) {
      console.error('phone microphone', e);
      fail('unsupported');
    }
  };
  emit(INITIAL);
  void start();
  return {
    close: () => {
      if (done) return;
      stop();
      emit({ ...last, phase: 'closed', error: null, latencyMs: null });
    },
  };
}
