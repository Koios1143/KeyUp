import { BASE } from '../api/client';
import { INITIAL, type PhoneMicError, type PhoneMicState } from './link';
import type { ToWorker } from './mic.worker';
import MicWorker from './mic.worker?worker';
import tapUrl from './tap.worklet?worker&url';

export type { PhoneMicError, PhoneMicPhase, PhoneMicState } from './link';
export type PhoneMicLink = { close(): void };
export type PhoneMicOptions = {
  /** Opened and stopped by the caller */
  stream: MediaStream;
  /** Reconnect code used in `/ws?client=`, by which the host recognizes who it is */
  client: string;
  onstate: (s: PhoneMicState) => void;
};

/**
 * Capture latency reported by the phone. Most browsers report only the buffer length, so count at
 * least 10 ms.
 */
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
  // Firefox does not accept a sample rate different from the microphone's.
  try {
    return make({ latencyHint: 'interactive', sampleRate: 48_000 });
  } catch {
    return make({ latencyHint: 'interactive' });
  }
}

/**
 * Send microphone audio straight to a host that uses native audio. Only usable in a local room;
 * browser playback and online rooms use WebRTC.
 */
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
      // The output stays silent; it is connected to the destination so that every browser keeps
      // running it.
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
