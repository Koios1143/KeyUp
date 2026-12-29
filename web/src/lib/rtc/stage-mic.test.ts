import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '../api/types';
import { Rtc } from './rtc.svelte';

const stream = () => {
    const track = { enabled: true, readyState: 'live', getSettings: () => ({}), stop: vi.fn() };
    return { getAudioTracks: () => [track], getTracks: () => [track] } as unknown as MediaStream;
  },
  stage = (s: MediaStream | null) => ({ micStream: () => s }),
  me = { id: 'b', kind: 'singer', mic: false, connected: true, order: 0, profile: null };

describe('the microphone of a stage in an online room', () => {
  let rtc: Rtc, own: MediaStream;
  beforeEach(() => {
    vi.useFakeTimers();
    const node = () => ({ connect() {}, disconnect() {} });
    vi.stubGlobal(
      'AudioContext',
      class {
        resume = async () => {};
        close = async () => {};
        createAnalyser = () => ({ ...node(), fftSize: 0, getFloatTimeDomainData() {} });
        createMediaStreamSource = node;
      },
    );
    own = stream();
    const events = { addEventListener() {}, removeEventListener() {} };
    for (const [k, v] of Object.entries({ ...events, document: events })) vi.stubGlobal(k, v);
    vi.stubGlobal('navigator', {
      mediaDevices: {
        getUserMedia: async () => own,
        enumerateDevices: async () => [],
        ...events,
      },
    });
    const room = {
      mode: 'turns',
      is_local: false,
      members: [me],
      phase: 'idle',
      transport: { playing: false },
    } as unknown as Room;
    Object.assign(me, { mic: false, kind: 'singer' });
    rtc = new Rtc({
      room: () => room,
      me: () => 'b',
      online: () => true,
      ice: () => [],
      now: () => performance.now(),
      send: (m) => {
        if (m.type === 'set_member' && m.mic !== null) me.mic = !!m.mic;
      },
      onSignal: () => () => {},
      become: () => {},
    });
  });
  afterEach(() => {
    rtc.end();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  const tick = () => vi.advanceTimersByTimeAsync(1100);

  it('is replaced when the singer leaves the stage and opens it again', async () => {
    const first = stream(),
      second = stream(),
      close = rtc.openStage(stage(first));
    await tick();
    expect(rtc.micStream).toBe(first);
    expect(me.mic).toBe(true);
    close();
    await tick();
    expect(rtc.mic).toBe('off');
    expect(me.mic).toBe(false);
    let opened: MediaStream | null = null;
    rtc.openStage({ micStream: () => opened });
    await tick();
    expect(rtc.mic).toBe('off');
    opened = second;
    await tick();
    expect(rtc.micStream).toBe(second);
    expect(me.mic).toBe(true);
  });
  it('is off for the others once the singer looks at other pages', async () => {
    const close = rtc.openStage(stage(stream()));
    await tick();
    expect(me.mic).toBe(true);
    close();
    me.kind = 'remote';
    await tick();
    expect(me.mic).toBe(false);
    expect(rtc.allowed).toBe(true);
  });
  it('is replaced when the next stage opens at once', async () => {
    const second = stream();
    rtc.openStage(stage(stream()))();
    rtc.openStage(stage(null));
    rtc.openStage(stage(second));
    await tick();
    expect(rtc.micStream).toBe(second);
  });
  it('is replaced when the stage switches to another microphone', async () => {
    let now = stream();
    rtc.openStage({ micStream: () => now });
    await tick();
    now = stream();
    await tick();
    expect(rtc.micStream).toBe(now);
  });
  it('gives way to the microphone that was on before the stage', async () => {
    rtc.joinCall();
    await rtc.micOn();
    expect(rtc.micStream).toBe(own);
    const close = rtc.openStage(stage(stream()));
    expect(rtc.micStream).not.toBe(own);
    close();
    await tick();
    expect(rtc.micStream).toBe(own);
    expect(rtc.mic).toBe('on');
  });
  it('stays muted when it changes', async () => {
    const second = stream();
    rtc.openStage(stage(stream()))();
    rtc.setMuted(true);
    rtc.openStage(stage(second));
    await tick();
    expect(second.getAudioTracks()[0].enabled).toBe(false);
    rtc.setMuted(false);
  });
});
