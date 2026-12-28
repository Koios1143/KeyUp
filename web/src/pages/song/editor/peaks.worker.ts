import { compute } from './peaks';
self.onmessage = (e: MessageEvent<{ channels: Float32Array[]; sampleRate: number }>) => {
  const p = compute(e.data.channels, e.data.sampleRate);
  (self as unknown as Worker).postMessage(
    p,
    p.levels.map((l) => l.buffer as ArrayBuffer),
  );
};
