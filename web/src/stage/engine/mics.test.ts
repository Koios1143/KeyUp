import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeContext, fakeMicrophones, settle } from './testing/audio';

vi.mock('./voice', async () => (await import('./testing/audio')).fakeVoice());
import { DEFAULT_MICS, defaultMic, Mics, type MicOptions } from './mics';

const WASM = {} as WebAssembly.Module,
  opts = (x: Partial<MicOptions> = {}): MicOptions => ({
    ...DEFAULT_MICS,
    mics: [defaultMic()],
    ...x,
  });
describe('Mics', () => {
  let hw: ReturnType<typeof fakeMicrophones>;
  const make = (module: Promise<WebAssembly.Module | null> = Promise.resolve(WASM)) =>
      new Mics(
        fakeContext(),
        () => {},
        () => {},
        () => {},
        module,
      ),
    kind = (m: Mics) =>
      [...(m as unknown as { live: Map<number, { voice: { kind: string } }> }).live.values()].map(
        (l) => l.voice.kind,
      );
  beforeEach(() => {
    hw = fakeMicrophones();
  });
  afterEach(() => vi.unstubAllGlobals());

  it('keeps one stream when the settings change during the permission prompt', async () => {
    const m = make();
    void m.apply(opts());
    await settle();
    void m.apply(opts({ monitor: 'software' }));
    await settle();
    expect(hw.asked).toHaveLength(2);
    hw.asked[1].grant();
    await settle();
    hw.asked[0].grant();
    await settle();
    expect(hw.live).toHaveLength(1);
    expect(m.states[0].status).toBe('on');
    m.dispose();
    expect(hw.live).toHaveLength(0);
  });
  it('closes a microphone that is allowed after leaving', async () => {
    const m = make();
    void m.apply(opts());
    await settle();
    m.dispose();
    hw.asked[0].grant();
    await settle();
    expect(hw.live).toHaveLength(0);
    expect(m.states).toEqual([]);
  });
  it('a late refusal of the first prompt does not mark the working microphone', async () => {
    const m = make();
    void m.apply(opts());
    await settle();
    void m.apply(opts({ monitor: 'software' }));
    await settle();
    hw.asked[1].grant();
    await settle();
    hw.asked[0].deny();
    await settle();
    expect(m.states[0].status).toBe('on');
  });
  it('uses the full effects also when settings change while the module loads', async () => {
    let ready!: (m: WebAssembly.Module | null) => void;
    const m = make(
      new Promise((r) => {
        ready = r;
      }),
    );
    void m.apply(opts());
    void m.apply(opts({ monitor: 'software' }));
    await settle();
    expect(hw.asked).toHaveLength(0);
    ready(WASM);
    await settle();
    expect(hw.asked).toHaveLength(1);
    hw.asked[0].grant();
    await settle();
    expect(kind(m)).toEqual(['full']);
    expect(m.full).toBe(true);
  });
  it('falls back to simple effects when there is no module', async () => {
    const m = make(Promise.resolve(null));
    void m.apply(opts());
    await settle();
    hw.asked[0].grant();
    await settle();
    expect(kind(m)).toEqual(['basic']);
    expect(m.full).toBe(false);
  });
  it('reports a refusal', async () => {
    const m = make();
    void m.apply(opts());
    await settle();
    hw.asked[0].deny();
    await settle();
    expect(m.states[0].status).toBe('denied');
  });
});
