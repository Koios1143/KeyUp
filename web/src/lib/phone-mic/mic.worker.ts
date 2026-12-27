import { Link, type PhoneMicState, type Wire } from './link';
/** 連線放在背景執行緒：介面忙碌時聲音不會停。 */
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
