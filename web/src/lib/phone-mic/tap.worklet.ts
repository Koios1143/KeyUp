/**
 * Send microphone audio to the background thread every three blocks (8 ms at 48 kHz), bypassing the
 * main thread.
 */
declare const currentFrame: number;
declare const registerProcessor: (name: string, c: unknown) => void;
declare const AudioWorkletProcessor: new () => { readonly port: MessagePort };
const SIZE = 384;
class Tap extends AudioWorkletProcessor {
  private out: MessagePort | null = null;
  private buf = new Float32Array(SIZE);
  private n = 0;
  private first = 0;
  private on = true;
  constructor() {
    super();
    this.port.onmessage = (e: MessageEvent<MessagePort | null>) => {
      this.out = e.data;
      this.on = !!e.data;
    };
  }
  process(inputs: Float32Array[][]) {
    const x = inputs[0];
    if (!x?.length || !this.out) return this.on;
    const len = x[0].length;
    if (this.n && this.first + this.n !== currentFrame) this.n = 0;
    for (let i = 0; i < len; i++) {
      if (!this.n) this.first = currentFrame + i;
      let v = 0;
      for (const c of x) v += c[i];
      this.buf[this.n++] = v / x.length;
      if (this.n === SIZE) {
        const b = this.buf;
        this.buf = new Float32Array(SIZE);
        this.n = 0;
        this.out.postMessage({ x: b, index: this.first }, [b.buffer]);
      }
    }
    return this.on;
  }
}
registerProcessor('phone-mic-tap', Tap);
