/** 必須第一個載入：攔下 signalsmith-stretch 註冊的處理器類別，讓播放器沿用它的 WASM，自己提供輸入。 */
type Ctor = new (options?: unknown) => AudioWorkletProcessorLike;
export type AudioWorkletProcessorLike = { readonly port: MessagePort };
type Scope = { registerProcessor(name: string, ctor: unknown): void };
const scope = globalThis as unknown as Scope;
const real = scope.registerProcessor.bind(globalThis);
let taken: Ctor | null = null;
scope.registerProcessor = (_name, ctor) => {
  taken = ctor as Ctor;
};
export function release(): { base: Ctor; register: (name: string, ctor: unknown) => void } {
  scope.registerProcessor = real;
  if (!taken) throw new Error('signalsmith-stretch did not register');
  return { base: taken, register: real };
}
