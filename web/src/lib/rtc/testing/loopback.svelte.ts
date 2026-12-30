/**
 * A page only for the loopback test, not part of production builds. Each tab is one member, with
 * BroadcastChannel in place of the server relaying signals.
 */
import type { ClientMessage, Member, PitchFrame, Room } from '../../api/types';
import { Rtc } from '../rtc.svelte';

const q = new URLSearchParams(location.search),
  me = q.get('me')!,
  ids = q.get('ids')!.split(','),
  mode = q.get('mode') as Room['mode'],
  singing = (q.get('sing') ?? '').split(','),
  AT = Number(q.get('at')),
  HZ = [700, 1500, 2600, 4100],
  BEAT = 1000;
const wall = () => performance.timeOrigin + performance.now(),
  bus = new BroadcastChannel('kara-loopback'),
  signals = new Set<(from: string, data: string) => void>(),
  sent: ClientMessage[] = [];
let gone = 0;
const member = (id: string, order: number): Member => ({
  id,
  kind: id.startsWith('ph') ? 'remote' : id.includes('stage') ? 'stage' : 'singer',
  profile: null,
  mic: singing.includes(id),
  connected: true,
  order,
  latency_ms: null,
  ready: false,
  watching: false,
});
const phoneTest = mode === 'local';
const room = $state<Room>({
  id: 'r',
  code: '583021',
  shared_mic: false,
  is_local: phoneTest,
  name: 'test',
  mode,
  phase: 'singing',
  host: ids[0],
  members: ids.map(member),
  queue: [],
  current: {
    id: 'q',
    singers: singing.map((id, i) => ({ part: (['a', 'b', 'c', 'd'] as const)[i], member_id: id })),
  } as unknown as Room['current'],
  transport: {
    playing: q.get('idle') === null,
    position_ms: 0,
    at: AT,
    rate: 1,
    key: 0,
    mix: { instrumental: 1, lead: 0, backing: 0, mic: 1 },
    fill_in: false,
  },
  history: [],
  round: 0,
  tonight: [],
  queue_locked: false,
  can_undo: false,
  party: {
    fair_queue: true,
    can_skip: 'members',
    can_insert: 'members',
    can_reorder: 'members',
    can_control: 'members',
    can_sing: 'everyone',
    can_clear: 'members',
    can_lock: 'members',
    can_once: 'everyone',
    can_import: 'members',
    start_countdown_s: 4,
    host_name: 'KeyUp',
    singer_defaults: { guide_level: 0.15, fill_in: false },
    allow_duplicates: true,
    max_per_person: null,
    max_queue: 20,
    max_list_songs: 5,
    max_song_minutes: 30,
    keep_requests: false,
    autoplay: true,
    show_result_ms: 12000,
    reactions: 'full',
    stage_tuning: 'person',
  },
  mics: [],
  phone_mics: [],
  feedback: { active: [] },
  revision: 1,
});
bus.onmessage = (e: MessageEvent<{ to: string; from: string; data: string }>) => {
  if (e.data.to === me) for (const f of signals) f(e.data.from, e.data.data);
};
const rtc = new Rtc({
  room: () => room,
  me: () => me,
  online: () => true,
  ice: () => [],
  now: wall,
  send: (m) => {
    sent.push(m);
    if (m.type === 'signal') bus.postMessage({ to: m.to, from: me, data: m.data });
  },
  onSignal: (f) => {
    signals.add(f);
    return () => {
      signals.delete(f);
    };
  },
  become: () => {},
  stageGone: () => {
    gone++;
  },
});

const WORKLET = `registerProcessor('onset', class extends AudioWorkletProcessor { constructor(o) { super(); this.f = o.processorOptions.hz; this.last = this.f.map(() => -1); }
  process([x]) { const s = x[0]; if (!s) return true; this.f.forEach((hz, i) => { const w = 2 * Math.cos(2 * Math.PI * hz / sampleRate); let a = 0, b = 0; for (const v of s) { const c = v + w * a - b; b = a; a = c; } const p = (a * a + b * b - w * a * b) / (s.length * s.length / 4); if (p > 0.004 && currentTime - this.last[i] > 0.3) this.port.postMessage({ i, t: currentTime }); if (p > 0.004) this.last[i] = currentTime; }); return true; } });`;
type Hit = { from: string; error: number; at: number };
const hits: Hit[] = [],
  pitch: { from: string | null; frames: PitchFrame[] }[] = [];
let delay = 0,
  gaps: number[] = [];
rtc.onPitch((from, _p, frames) => pitch.push({ from, frames }));

document.getElementById('go')!.onclick = async () => {
  const ctx = new AudioContext({ latencyHint: 'interactive', sampleRate: 48000 });
  await ctx.resume();
  await ctx.audioWorklet.addModule(
    URL.createObjectURL(new Blob([WORKLET], { type: 'text/javascript' })),
  );
  // Graph time to real time: take the largest recently observed difference, which removes jitter in
  // how far ahead rendering runs.
  const pairs: number[] = [];
  setInterval(() => {
    pairs.push(wall() - ctx.currentTime * 1000);
    if (pairs.length > 100) pairs.shift();
  }, 20);
  const base = () => Math.min(...pairs);
  const det = new AudioWorkletNode(ctx, 'onset', { processorOptions: { hz: HZ } }),
    out = ctx.createGain(),
    mute = ctx.createGain();
  mute.gain.value = 0;
  out.connect(det).connect(mute).connect(ctx.destination);
  const outMs = () => ((ctx.outputLatency || 0) + (ctx.baseLatency || 0)) * 1000;
  det.port.onmessage = (e: MessageEvent<{ i: number; t: number }>) => {
    const g = base() + e.data.t * 1000,
      heard = phoneTest ? g - AT : g + outMs() - delay - AT,
      error = (((heard % BEAT) + BEAT + BEAT / 2) % BEAT) - BEAT / 2;
    hits.push({ from: ids[e.data.i], error, at: wall() });
  };
  const dest = ctx.createMediaStreamDestination();
  if (singing.includes(me)) {
    const g = ctx.createGain();
    g.gain.value = 0;
    const o = ctx.createOscillator();
    o.frequency.value = HZ[ids.indexOf(me)];
    o.connect(g).connect(dest);
    o.start();
    let beat = 0;
    setInterval(() => {
      if (!pairs.length) return;
      const w = wall() + 60,
        k = Math.ceil((w - AT - delay) / BEAT);
      if (k <= beat) return;
      if (AT + k * BEAT + delay - wall() > 300) return;
      beat = k;
      const at = (AT + k * BEAT + delay - base()) / 1000;
      g.gain.setValueAtTime(0.5, at);
      g.gain.setValueAtTime(0, at + 0.06);
    }, 25);
  }
  const beats = singing.includes(me) && q.get('real') === null;
  if (beats) navigator.mediaDevices.getUserMedia = async () => dest.stream;
  const hook = {
    setPlaybackDelay: (ms: number) => {
      delay = ms;
    },
    position: () => wall() - delay - AT,
    audio: () => ({ context: ctx, destination: out as AudioNode }),
    micStream: () => (beats ? dest.stream : null),
  };
  if (me.startsWith('ph')) await rtc.startPhoneMic();
  else {
    rtc.openStage(hook);
    if (!phoneTest) rtc.joinCall();
  }
  // Phone microphones are not played by default, so connect straight to the detector.
  if (phoneTest && !me.startsWith('ph')) {
    let on = false;
    setInterval(() => {
      const m = rtc.phoneMics[0];
      if (m && !on) {
        on = true;
        ctx.createMediaStreamSource(m.stream).connect(det);
      }
    }, 100);
  }
  let was = Date.now();
  setInterval(() => {
    const n = Date.now();
    if (n - was > 400) gaps.push(n - was);
    was = n;
  }, 100);
};
Object.assign(window, {
  rtc,
  room,
  api: {
    read: () => ({
      me,
      delay,
      plan: rtc.delay,
      heardMs: rtc.heardMs,
      mic: rtc.mic,
      micError: rtc.micError,
      level: rtc.level,
      peers: $state.snapshot(rtc.peers),
      hits: hits.splice(0),
      pitch: pitch.splice(0),
      sent: sent.filter((m) => m.type !== 'signal'),
      phoneLatency: rtc.phoneMics[0]?.latencyMs() ?? null,
      gaps: gaps.splice(0),
    }),
    sendPitch: () => rtc.sendPitch('a', [{ t_ms: 1234, midi: 60.5, confidence: 0.9, rms_db: -18 }]),
    codec: async () => {
      const e = [
          ...(
            rtc as unknown as { entries: Map<string, { peer: { pc: RTCPeerConnection } }> }
          ).entries.values(),
        ][0],
        out: Record<string, unknown> = {};
      (await e.peer.pc.getStats()).forEach((r: Record<string, unknown>) => {
        if (r.type === 'codec') out.fmtp = r.sdpFmtpLine;
        if (r.type === 'outbound-rtp')
          Object.assign(out, {
            bytes: r.bytesSent,
            packets: r.packetsSent,
            target: r.targetBitrate,
          });
      });
      out.pair = e.peer.pc.getTransceivers().length;
      return out;
    },
    /** Audio packets received, and whether the local microphone was handed to anyone */
    inbound: async () => {
      let packets = 0,
        sending = 0;
      for (const e of (
        rtc as unknown as { entries: Map<string, { peer: { pc: RTCPeerConnection | null } }> }
      ).entries.values()) {
        sending += e.peer.pc?.getSenders().filter((s) => s.track).length ?? 0;
        (await e.peer.pc?.getStats())?.forEach((r: Record<string, unknown>) => {
          if (r.type === 'inbound-rtp') packets += Number(r.packetsReceived);
        });
      }
      return { packets, sending };
    },
    /** A modified client: greets directly to ask for a connection */
    knock: (to: string) =>
      bus.postMessage({ to, from: me, data: JSON.stringify({ t: 'hi', s: 'rogue', r: null }) }),
    gone: () => gone,
    start: () => rtc.startPhoneMic(),
    micOn: () => rtc.mic === 'on' || !!rtc.micStream,
    breakIce: () => {
      for (const e of (
        rtc as unknown as { entries: Map<string, { peer: { pc: RTCPeerConnection } }> }
      ).entries.values())
        e.peer.pc.close();
    },
    expel: (id: string) => {
      room.members = room.members.filter((m) => m.id !== id);
    },
    leave: (id: string) => {
      room.members = room.members.map((m) => (m.id === id ? { ...m, connected: false } : m));
    },
    back: (id: string) => {
      room.members = room.members.map((m) => (m.id === id ? { ...m, connected: true } : m));
    },
    setMode: (m: Room['mode']) => {
      room.mode = m;
    },
  },
});
