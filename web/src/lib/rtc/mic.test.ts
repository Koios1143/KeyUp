import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeContext, fakeMicrophones, settle } from '@/stage/engine/testing/audio';
import { fakeBrowser } from '../state/testing/ws';
import type { Link } from './rtc.svelte';

describe('call microphone', () => {
  let hw: ReturnType<typeof fakeMicrophones>;
  beforeEach(() => {
    fakeBrowser();
    hw = fakeMicrophones();
    vi.stubGlobal('isSecureContext', true);
    vi.stubGlobal(
      'AudioContext',
      class {
        constructor() {
          return Object.assign(fakeContext(), {
            resume: async () => {},
            close: async () => {},
            createAnalyser: () => ({ fftSize: 0 }),
          });
        }
      },
    );
    vi.stubGlobal('removeEventListener', () => {});
  });
  afterEach(() => vi.unstubAllGlobals());
  const make = async () => {
    const { Rtc } = await import('./rtc.svelte');
    const sent: unknown[] = [];
    const link: Link = {
      room: () => null,
      me: () => 'm1',
      online: () => true,
      ice: () => [],
      now: () => 0,
      send: (m) => void sent.push(m),
      onSignal: () => () => {},
      become() {},
    };
    return new Rtc(link);
  };

  it('stops a microphone that is allowed after leaving the call', async () => {
    const r = await make();
    r.joinCall();
    const on = r.micOn();
    await settle();
    r.leaveCall();
    hw.asked[0].grant();
    await settle();
    expect(await on).toBe(false);
    expect(hw.live).toHaveLength(0);
    expect(r.mic).toBe('off');
  });
  it('keeps only the last chosen device, and both callers get its result', async () => {
    const r = await make();
    r.joinCall();
    const a = r.micOn(),
      b = r.chooseMic('usb');
    await settle();
    hw.asked[1].grant();
    hw.asked[0].grant();
    expect(await a).toBe(true);
    expect(await b).toBe(true);
    expect(hw.live).toHaveLength(1);
    expect(r.mic).toBe('on');
    r.leaveCall();
    expect(hw.live).toHaveLength(0);
  });
  it('a late refusal of an old request is ignored', async () => {
    const r = await make();
    r.joinCall();
    void r.micOn();
    void r.chooseMic('usb');
    await settle();
    hw.asked[1].grant();
    await settle();
    hw.asked[0].deny();
    await settle();
    expect(r.mic).toBe('on');
    expect(r.micError).toBeNull();
    r.leaveCall();
  });
});
