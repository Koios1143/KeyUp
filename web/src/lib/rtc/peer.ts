import { tuneOpus } from './sdp';
import { nextBitrate, readStats, type Counters, type Sample } from './stats';
import { packPitch, parseData, type PeerData, type Signal } from './wire';
import type { Part, PitchFrame } from '../api/types';

export type PeerState = 'waiting' | 'connecting' | 'connected' | 'reconnecting' | 'closed';
export type PeerEvents = {
  send: (s: Signal) => void;
  state: (s: PeerState) => void;
  track: (stream: MediaStream, receiver: RTCRtpReceiver) => void;
  data: (m: PeerData) => void;
};
type Body<T = Signal> = T extends Signal ? Omit<T, 's' | 'r'> : never;
const newSid = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(6)), (b) =>
    b.toString(16).padStart(2, '0'),
  ).join('');
const HELLO_MS = [1500, 3000, 5000, 10_000],
  LOST_MS = 2500,
  RESET_MS = 12_000;

/**
 * One peer-to-peer connection. Uses standard perfect negotiation;
 * to avoid duplicate m-lines from both sides adding tracks at once, the impolite side always makes
 * the first offer.
 */
export class Peer {
  pc: RTCPeerConnection | null = null;
  state: PeerState = 'waiting';
  sample: Sample | null = null;
  bitrate = 0;
  private sid = newSid();
  private remote: string | null = null;
  private makingOffer = false;
  private ignoreOffer = false;
  private answerPending = false;
  private sender: RTCRtpSender | null = null;
  private channel: RTCDataChannel | null = null;
  private queue: Promise<void> = Promise.resolve();
  private early: RTCIceCandidateInit[] = [];
  private outIce: RTCIceCandidateInit[] = [];
  private iceTimer?: ReturnType<typeof setTimeout>;
  private hiTimer?: ReturnType<typeof setTimeout>;
  private lostTimer?: ReturnType<typeof setTimeout>;
  private resetTimer?: ReturnType<typeof setTimeout>;
  private tries = 0;
  private counters?: Counters;
  private since = 0;

  constructor(
    readonly id: string,
    readonly polite: boolean,
    private track: MediaStreamTrack | null,
    private opts: { ice: () => RTCIceServer[]; cap: () => number },
    private on: PeerEvents,
  ) {
    this.greet();
  }

  // ---- Setup ----
  private post(m: Body) {
    this.on.send({ ...m, s: this.sid, r: this.remote } as Signal);
  }
  /** The other side may not be open yet, so keep greeting until connected. */
  private greet() {
    clearTimeout(this.hiTimer);
    if (this.state === 'closed') return;
    this.post({ t: 'hi' });
    this.hiTimer = setTimeout(
      () => {
        if (this.state !== 'connected' && !this.pc?.remoteDescription) this.greet();
      },
      HELLO_MS[Math.min(this.tries++, HELLO_MS.length - 1)],
    );
  }
  private set(s: PeerState) {
    if (this.state === s) return;
    this.state = s;
    this.on.state(s);
  }
  private open() {
    if (this.pc) return this.pc;
    const pc = (this.pc = new RTCPeerConnection({
      iceServers: this.opts.ice(),
      bundlePolicy: 'max-bundle',
    }));
    this.set(this.state === 'reconnecting' ? 'reconnecting' : 'connecting');
    this.bitrate = Math.min(128_000, this.opts.cap());
    pc.onnegotiationneeded = () => this.offer(pc);
    pc.onicecandidate = ({ candidate }) => {
      if (!candidate) return;
      this.outIce.push(candidate.toJSON());
      this.iceTimer ??= setTimeout(() => {
        this.iceTimer = undefined;
        this.post({ t: 'ice', c: this.outIce.splice(0) });
      }, 40);
    };
    pc.ontrack = (e) => this.on.track(e.streams[0] ?? new MediaStream([e.track]), e.receiver);
    pc.onconnectionstatechange = () => this.watch(pc);
    const ch = (this.channel = pc.createDataChannel('kara', {
      negotiated: true,
      id: 1,
      ordered: false,
      maxRetransmits: 0,
    }));
    ch.onmessage = (e) => {
      const m = parseData(e.data);
      if (m) this.on.data(m);
    };
    clearTimeout(this.resetTimer);
    this.resetTimer = setTimeout(() => {
      if (this.pc === pc && pc.connectionState !== 'connected') this.reset();
    }, RESET_MS * 1.5);
    if (!this.polite) {
      this.sender = pc.addTransceiver(this.track ?? 'audio', { direction: 'sendrecv' }).sender;
      void this.limit();
    }
    return pc;
  }
  private async offer(pc: RTCPeerConnection) {
    try {
      this.makingOffer = true;
      await pc.setLocalDescription();
      if (pc === this.pc && pc.localDescription)
        this.post({
          t: 'sdp',
          d: { type: pc.localDescription.type, sdp: pc.localDescription.sdp },
        });
    } catch {
      /* The state has changed; the next negotiation starts over */
    } finally {
      this.makingOffer = false;
    }
  }
  private watch(pc: RTCPeerConnection) {
    if (pc !== this.pc) return;
    clearTimeout(this.lostTimer);
    const s = pc.connectionState;
    if (s === 'connected') {
      this.tries = 0;
      clearTimeout(this.hiTimer);
      clearTimeout(this.resetTimer);
      this.since = performance.now();
      this.set('connected');
      void this.limit();
    } else if (s === 'disconnected' || s === 'failed') {
      this.set('reconnecting');
      this.lostTimer = setTimeout(
        () => {
          if (this.pc === pc && pc.connectionState !== 'connected') {
            this.restart();
            this.resetTimer = setTimeout(() => {
              if (this.pc === pc && pc.connectionState !== 'connected') this.reset();
            }, RESET_MS);
          }
        },
        s === 'failed' ? 0 : LOST_MS,
      );
    }
  }
  /** Find a new route after switching networks without dropping the existing connection. */
  restart() {
    if (this.pc && this.pc.signalingState !== 'closed') this.pc.restartIce();
    else this.greet();
  }
  /** Restart the whole connection. The other side restarts too when it sees a new id. */
  reset() {
    this.drop();
    this.sid = newSid();
    this.remote = null;
    this.tries = 0;
    this.set('reconnecting');
    this.greet();
  }
  private drop() {
    [this.iceTimer, this.hiTimer, this.lostTimer, this.resetTimer].forEach(clearTimeout);
    this.iceTimer = undefined;
    const pc = this.pc;
    this.pc = null;
    this.sender = null;
    this.channel = null;
    this.early = [];
    this.outIce = [];
    this.sample = null;
    this.counters = undefined;
    this.makingOffer = this.ignoreOffer = this.answerPending = false;
    if (pc) {
      pc.onnegotiationneeded = pc.onicecandidate = pc.ontrack = pc.onconnectionstatechange = null;
      pc.close();
    }
  }
  close(tell = true) {
    if (this.state === 'closed') return;
    if (tell) this.post({ t: 'bye' });
    this.drop();
    this.set('closed');
  }

  // ---- Negotiation ----
  receive(m: Signal) {
    this.queue = this.queue
      .then(() => this.handle(m))
      .catch(() => {
        if (this.state !== 'closed') this.reset();
      });
    return this.queue;
  }
  private async handle(m: Signal) {
    if (this.state === 'closed') return;
    if (m.t === 'bye') {
      if (m.s === this.remote) {
        this.drop();
        this.sid = newSid();
        this.remote = null;
        this.set('waiting');
        this.tries = 2;
        this.hiTimer = setTimeout(() => this.greet(), 3000);
      }
      return;
    }
    if (m.r !== null && m.r !== this.sid) {
      if (m.t === 'hi' && m.s !== this.remote) this.meet(m.s);
      return;
    }
    if (m.s !== this.remote) this.meet(m.s);
    else if (m.t === 'hi' && m.r === null) this.post({ t: 'hi' });
    if (m.t === 'hi') {
      if (!this.polite) this.open();
      return;
    }
    const pc = this.open();
    if (m.t === 'sdp') {
      const ready = !this.makingOffer && (pc.signalingState === 'stable' || this.answerPending),
        collision = m.d.type === 'offer' && !ready;
      this.ignoreOffer = !this.polite && collision;
      if (this.ignoreOffer) return;
      this.answerPending = m.d.type === 'answer';
      await pc.setRemoteDescription({ type: m.d.type, sdp: tuneOpus(m.d.sdp) });
      this.answerPending = false;
      for (const c of this.early.splice(0)) await pc.addIceCandidate(c).catch(() => {});
      if (m.d.type !== 'offer') return;
      if (!this.sender) {
        const tr = pc.getTransceivers()[0];
        if (tr) {
          tr.direction = 'sendrecv';
          this.sender = tr.sender;
          await this.sender.replaceTrack(this.track);
        }
      }
      await pc.setLocalDescription();
      if (pc === this.pc && pc.localDescription)
        this.post({
          t: 'sdp',
          d: { type: pc.localDescription.type, sdp: pc.localDescription.sdp },
        });
      void this.limit();
    } else if (m.t === 'ice') {
      if (!pc.remoteDescription) {
        this.early.push(...m.c);
        return;
      }
      for (const c of m.c)
        try {
          await pc.addIceCandidate(c);
        } catch (e) {
          if (!this.ignoreOffer) throw e;
        }
    }
  }
  /** The other side is a new connection (first meeting, or it was reloaded). */
  private meet(sid: string) {
    if (this.pc && this.remote) {
      this.drop();
      this.set('reconnecting');
    }
    this.remote = sid;
    this.post({ t: 'hi' });
  }

  // ---- Sending ----
  async setTrack(track: MediaStreamTrack | null) {
    if (track === this.track) return;
    this.track = track;
    await this.sender?.replaceTrack(track).catch(() => {});
  }
  private async limit() {
    const s = this.sender;
    if (!s) return;
    const p = s.getParameters();
    if (!p.encodings?.length) return;
    p.encodings[0].maxBitrate = this.bitrate;
    p.encodings[0].priority = 'high';
    p.encodings[0].networkPriority = 'high';
    await s.setParameters(p).catch(() => {});
  }
  get canSend() {
    return this.channel?.readyState === 'open';
  }
  send(m: PeerData | string) {
    const c = this.channel;
    if (c?.readyState === 'open' && c.bufferedAmount < 65_536)
      c.send(typeof m === 'string' ? m : JSON.stringify(m));
  }
  sendPitch(part: Part, frames: PitchFrame[]) {
    this.send(packPitch(part, frames));
  }

  /** Once a second: read the stats and adjust the bitrate. */
  async poll(): Promise<Sample | null> {
    const pc = this.pc;
    if (!pc || pc.connectionState !== 'connected') return (this.sample = null);
    const report = await pc.getStats().catch(() => null);
    if (!report || pc !== this.pc) return null;
    const list: Record<string, unknown>[] = [];
    report.forEach((r) => list.push(r));
    const s = readStats(list, this.counters);
    this.counters = s.counters;
    s.jitterBufferMs ??= this.sample?.jitterBufferMs ?? null;
    this.sample = s;
    const cap = this.opts.cap(),
      next =
        performance.now() - this.since < 5000
          ? Math.min(cap, this.bitrate)
          : nextBitrate(this.bitrate, cap, s);
    if (Math.abs(next - this.bitrate) > 2000 || next > cap) {
      this.bitrate = next;
      void this.limit();
    }
    return s;
  }
}
