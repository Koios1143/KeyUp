/**
 * Must be loaded first: intercept the processor class registered by signalsmith-stretch, so the
 * player reuses its WASM and supplies the input itself.
 */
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
