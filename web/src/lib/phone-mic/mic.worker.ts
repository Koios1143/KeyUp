import { Link, type PhoneMicState, type Wire } from './link';
/** The connection lives in a background thread: audio does not stop when the interface is busy. */
export type ToWorker =
  | { type: 'open'; url: string; rate: number; captureMs: number; port: MessagePort }
  | { type: 'close' };
const scope = self as unknown as {
  postMessage(s: PhoneMicState): void;
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
};
let link: Link | null = null;
scope.onmessage = ({ data: m }) => {
  if (m.type === 'close') {
    link?.end(null);
    return;
  }
  link = new Link({
    dial: () => {
      const ws = new WebSocket(m.url);
      ws.binaryType = 'arraybuffer';
      return ws as unknown as Wire;
    },
    now: () => performance.timeOrigin + performance.now(),
    onstate: (s) => scope.postMessage(s),
    captureMs: m.captureMs,
  });
  m.port.onmessage = (e: MessageEvent<{ x: Float32Array; index: number }>) =>
    link?.audio(e.data.x, m.rate, e.data.index);
};
