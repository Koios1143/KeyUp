import { describe, expect, it } from 'vitest';
import type { ClientKind, Member, Room, RoomMode } from '../api/types';
import { MAX_DELAY_MS, oneWayMs, performers, planFor, planRoom, settle, singersOf } from './delays';
import { iceServers, managedIce, toServers, validUrls } from './ice';
import { tuneOpus } from './sdp';
import { MIN_BITRATE, nextBitrate, quality, readStats } from './stats';
import { accepts, isFull, isOnline, mayHear, micTarget, wantedPeers } from './topology';
import { packPitch, parseData, parseSignal } from './wire';

const mem = (
  id: string,
  order: number,
  kind: ClientKind = 'singer',
  o: Partial<Member> = {},
): Member => ({
  id,
  kind,
  order,
  mic: true,
  connected: true,
  profile: { id: `p-${id}`, name: id } as Member['profile'],
  latency_ms: null,
  ready: false,
  watching: false,
  ...o,
});
const mk = (mode: RoomMode, members: Member[], o: Partial<Room> = {}): Room => ({
  id: 'r',
  code: '583021',
  shared_mic: false,
  is_local: false,
  name: 'x',
  mode,
  phase: 'singing',
  host: members[0]?.id,
  members,
  queue: [],
  current: { singers: [] } as unknown as Room['current'],
  transport: { playing: true } as Room['transport'],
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
  ...o,
});

describe('delays', () => {
  const lat: Record<string, number> = {
      ab: 80,
      ac: 100,
      ad: 150,
      bc: 60,
      bd: 90,
      cd: 70,
      ba: 80,
      ca: 100,
      da: 150,
      cb: 60,
      db: 90,
      dc: 70,
    },
    L = (i: string, n: string) => lat[i + n];
  /**
   * Verifies the definition itself: the song position n hears i singing at time T should equal n's
   * backing track position.
   */
  const heardAt = (T: number, from: number, path: number, pad: number) => T - pad - path - from;
  it('chain: every singer hears all earlier singers on the beat', () => {
    const p = planRoom('chain', ['a', 'b', 'c', 'd'], ['a', 'b', 'c'], L);
    expect(p.get('a')!.delay).toBe(0);
    expect(p.get('b')!.delay).toBe(80);
    expect(p.get('c')!.delay).toBe(140);
    for (const [me, plan] of p)
      for (const v of plan.voices.filter((x) => x.audible)) {
        const T = 100_000;
        expect(heardAt(T, p.get(v.id)!.delay, L(v.id, me), v.pad)).toBeCloseTo(T - plan.delay, 6);
        expect(v.late).toBe(0);
      }
  });
  it('chain: nobody hears later singers, the audience hears everyone', () => {
    const p = planRoom('chain', ['a', 'b', 'c', 'd'], ['a', 'b', 'c'], L),
      hears = (x: string) =>
        p
          .get(x)!
          .voices.filter((v) => v.audible)
          .map((v) => v.id);
    expect(hears('a')).toEqual([]);
    expect(hears('b')).toEqual(['a']);
    expect(hears('c')).toEqual(['a', 'b']);
    expect(hears('d')).toEqual(['a', 'b', 'c']);
    expect(p.get('d')!.delay).toBe(210);
  });
  it('turns: listeners delay by the path from the singer', () => {
    const p = planRoom('turns', ['a', 'b', 'c'], ['b'], L);
    expect(p.get('b')).toMatchObject({ delay: 0 });
    expect(p.get('b')!.voices.every((v) => !v.audible)).toBe(true);
    expect(p.get('a')!.delay).toBe(80);
    expect(p.get('c')!.delay).toBe(60);
  });
  it('split: singers stay on time and know how late the others are, listeners are aligned', () => {
    const p = planRoom('split', ['a', 'b', 'c'], ['a', 'b'], L);
    expect(p.get('a')!.delay).toBe(0);
    expect(p.get('b')!.voices.find((v) => v.id === 'a')).toMatchObject({
      audible: true,
      pad: 0,
      late: 80,
    });
    expect(p.get('c')!.delay).toBe(100);
    expect(p.get('c')!.voices.find((v) => v.id === 'b')!.pad).toBe(40);
  });
  it('free talk between songs and in local mode', () => {
    for (const x of [
      planFor('chain', 'a', ['a', 'b'], [{ id: 'b', delay: 80, latency: 80 }], false),
      planFor('local', 'a', ['a'], [{ id: 'b', delay: 0, latency: 80 }], true),
    ]) {
      expect(x.delay).toBe(0);
      expect(x.voices[0]).toMatchObject({ audible: true, pad: 0 });
    }
  });
  it('uses the server default when unmeasured and caps the delay', () => {
    expect(planFor('turns', 'b', ['a'], [{ id: 'a', delay: 0, latency: null }], true).delay).toBe(
      120,
    );
    const far = planFor('turns', 'b', ['a'], [{ id: 'a', delay: 0, latency: 4000 }], true);
    expect(far.delay).toBe(MAX_DELAY_MS);
    expect(far.voices[0]).toMatchObject({ pad: 0, late: 2500 });
  });
  it('settle raises at once, lowers only after 8 s, resets when idle', () => {
    let s = settle({ delay: 0, lowSince: null }, 82, 0, true);
    expect(s.delay).toBe(95);
    s = settle(s, 88, 1000, true);
    expect(s.delay).toBe(95);
    s = settle(s, 120, 2000, true);
    expect(s.delay).toBe(130);
    s = settle(s, 60, 3000, true);
    expect(s.delay).toBe(130);
    s = settle(s, 60, 9000, true);
    expect(s.delay).toBe(130);
    s = settle(s, 60, 11_000, true);
    expect(s.delay).toBe(70);
    expect(settle(s, 0, 12_000, false).delay).toBe(0);
  });
  it('one way latency needs a round trip time', () => {
    expect(oneWayMs({ rttMs: null, jitterBufferMs: 20, captureMs: 10, outputMs: 0 })).toBeNull();
    const near = oneWayMs({ rttMs: 0, jitterBufferMs: 20, captureMs: 10, outputMs: 0 })!;
    expect(oneWayMs({ rttMs: 40, jitterBufferMs: 20, captureMs: 10, outputMs: 0 })! - near).toBe(
      20,
    );
  });
  it('picks singers per mode', () => {
    const m = [
      mem('a', 1),
      mem('b', 0),
      mem('c', 2, 'singer', { mic: false }),
      mem('d', 3, 'remote'),
    ];
    expect(performers(mk('chain', m)).map((x) => x.id)).toEqual(['b', 'a', 'c']);
    expect(singersOf(mk('chain', m))).toEqual(['b', 'a']);
    const cur = {
      singers: [
        { part: 'a', member_id: 'c' },
        { part: 'b', profile: { id: 'p-a' } },
      ],
    } as unknown as Room['current'];
    expect(singersOf(mk('turns', m, { current: cur }))).toEqual(['a', 'c']);
    expect(singersOf(mk('turns', m, { current: null }))).toEqual([]);
    const asked = {
      singers: [{ part: 'a', member_id: 'd', profile: { id: 'p-a' } }],
    } as unknown as Room['current'];
    expect(singersOf(mk('turns', m, { current: asked }))).toEqual(['a']);
  });
});

describe('topology', () => {
  const call = { call: true, phoneMic: false, stage: false },
    phone = { call: false, phoneMic: true, stage: false },
    stage = { call: false, phoneMic: false, stage: true };
  it('full mesh of six at most', () => {
    const m = Array.from({ length: 8 }, (_, i) => mem(`m${i}`, i)),
      r = mk('chain', m);
    expect(wantedPeers(r, 'm2', call)).toEqual(['m0', 'm1', 'm3', 'm4', 'm5']);
    expect(wantedPeers(r, 'm7', call)).toEqual([]);
    expect(isFull(r, 'm7')).toBe(true);
    expect(isFull(r, 'm0')).toBe(false);
  });
  it('the room says whether it is local, not its code', () => {
    expect(isOnline(mk('local', [], { is_local: true }))).toBe(false);
    expect(isOnline(mk('chain', [], { code: '4827' }))).toBe(true);
    expect(isOnline(null)).toBe(false);
  });
  it('no call in local mode', () =>
    expect(wantedPeers(mk('local', [mem('a', 0), mem('b', 1)]), 'a', call)).toEqual([]));
  it('phone goes to its own stage, otherwise to the host', () => {
    const local = mk(
      'local',
      [
        mem('s1', 0, 'stage'),
        mem('s2', 1, 'stage'),
        mem('ph', 2, 'remote', { profile: { id: 'p-s2' } as Member['profile'] }),
        mem('x', 3, 'remote'),
      ],
      { is_local: true, host: 's1' },
    );
    expect(micTarget(local, 'ph')).toBe('s2');
    expect(wantedPeers(local, 'x', phone)).toEqual(['s1']);
    expect(accepts(local, 's1', 'x', stage)).toBe(true);
    expect(accepts(local, 's2', 'x', stage)).toBe(false);
    expect(accepts(local, 's1', 'nobody', stage)).toBe(false);
  });
  it('in a local room only a stage gets the phone microphone', () => {
    const rogue = mem('g', 0),
      ph = mem('ph', 1, 'remote'),
      local = (m: Member[], host?: string) => mk('local', m, { is_local: true, host });
    for (const r of [
      local([rogue, ph]),
      local([rogue, ph], 'g'),
      local([rogue, ph, mem('s', 2, 'stage', { connected: false })], 's'),
      local([mem('g', 0, 'singer', { profile: ph.profile }), ph]),
    ]) {
      expect(micTarget(r, 'ph')).toBeNull();
      expect(wantedPeers(r, 'ph', phone)).toEqual([]);
      expect(accepts(r, 'ph', 'g', phone)).toBe(false);
      expect(mayHear(r, 'ph', 'g', phone)).toBe(false);
      expect(accepts(r, 'g', 'ph', stage)).toBe(false);
    }
    const open = local([rogue, ph, mem('s', 2, 'stage')], 'g');
    expect(micTarget(open, 'ph')).toBe('s');
    expect(wantedPeers(open, 'ph', phone)).toEqual(['s']);
    expect(accepts(open, 'ph', 'g', phone)).toBe(false);
    expect(accepts(open, 's', 'g', stage)).toBe(false);
  });
  it('a stage takes a phone but never sends its own microphone back', () => {
    const local = mk('local', [mem('s', 0, 'stage'), mem('ph', 1, 'remote')], {
      is_local: true,
      host: 's',
    });
    expect(accepts(local, 's', 'ph', stage)).toBe(true);
    expect(mayHear(local, 's', 'ph', stage)).toBe(false);
    expect(mayHear(local, 'ph', 's', phone)).toBe(true);
    const online = mk('turns', [
        mem('a', 0),
        mem('b', 1),
        mem('ph', 2, 'remote', { profile: { id: 'p-a' } as Member['profile'] }),
      ]),
      use = { call: true, phoneMic: false, stage: true };
    expect(accepts(online, 'a', 'ph', use)).toBe(true);
    expect(mayHear(online, 'a', 'ph', use)).toBe(false);
    expect(mayHear(online, 'a', 'b', use)).toBe(true);
    expect(wantedPeers(online, 'ph', phone)).toEqual(['a']);
    expect(accepts(online, 'b', 'ph', use)).toBe(false);
    expect(accepts(online, 'ph', 'b', phone)).toBe(false);
  });
  it('in an online room a stranger cannot attach a phone to my stage', () => {
    const r = mk('turns', [mem('a', 0), mem('x', 1, 'remote')]);
    expect(micTarget(r, 'x')).toBeNull();
    expect(accepts(r, 'a', 'x', { call: true, phoneMic: false, stage: true })).toBe(false);
  });
});

describe('sdp', () => {
  const sdp = [
    'v=0',
    'm=audio 9 UDP/TLS/RTP/SAVPF 111 63',
    'a=rtpmap:111 opus/48000/2',
    'a=fmtp:111 minptime=20;useinbandfec=1;usedtx=1',
    'a=ptime:20',
    'a=rtpmap:63 red/48000/2',
    'a=fmtp:63 111/111',
    'm=application 9 UDP/DTLS/SCTP webrtc-datachannel',
    '',
  ].join('\r\n');
  it('sets opus parameters once and leaves the rest', () => {
    const out = tuneOpus(sdp),
      f = out.split('\r\n').filter((l) => l.startsWith('a=fmtp:111'));
    expect(f).toHaveLength(1);
    for (const x of [
      'usedtx=0',
      'stereo=0',
      'useinbandfec=1',
      'minptime=10',
      'maxaveragebitrate=510000',
    ])
      expect(f[0]).toContain(x);
    expect(out.match(/a=ptime:/g)).toHaveLength(1);
    expect(out).toContain('a=ptime:10');
    expect(out).toContain('a=fmtp:63 111/111');
    expect(tuneOpus(out)).toBe(out);
  });
  it('adds a missing fmtp and ignores sdp without opus', () => {
    expect(tuneOpus('m=audio 9 X 111\na=rtpmap:111 opus/48000/2')).toContain(
      'a=fmtp:111 minptime=10',
    );
    expect(tuneOpus('m=audio 9 X 0\na=rtpmap:0 PCMU/8000')).toBe(
      'm=audio 9 X 0\na=rtpmap:0 PCMU/8000',
    );
  });
});

describe('stats', () => {
  const rep = (jb: number, n: number, rec: number, lost: number) => [
    { id: 't', type: 'transport', selectedCandidatePairId: 'cp' },
    {
      id: 'cp',
      type: 'candidate-pair',
      currentRoundTripTime: 0.05,
      availableOutgoingBitrate: 300_000,
      localCandidateId: 'l',
      remoteCandidateId: 'r',
    },
    { id: 'l', type: 'local-candidate', candidateType: 'relay' },
    { id: 'r', type: 'remote-candidate', candidateType: 'host' },
    {
      id: 'i',
      type: 'inbound-rtp',
      kind: 'audio',
      jitterBufferDelay: jb,
      jitterBufferEmittedCount: n,
      packetsReceived: rec,
      packetsLost: lost,
      jitter: 0.004,
    },
    { id: 'o', type: 'remote-inbound-rtp', kind: 'audio', fractionLost: 0.02 },
  ];
  it('reads deltas, not lifetime averages', () => {
    const a = readStats(rep(480, 48_000 * 10, 1000, 100)),
      b = readStats(rep(480 + 0.03 * 48_000, 48_000 * 11, 1100, 100), a.counters);
    expect(a.jitterBufferMs).toBeCloseTo(1);
    expect(b.jitterBufferMs).toBeCloseTo(30);
    expect(b.loss).toBe(0);
    expect(b).toMatchObject({ rttMs: 50, relay: true, sendLoss: 0.02 });
  });
  it('grades and adapts', () => {
    expect(quality(null)).toBe('unknown');
    expect(quality({ rttMs: 30, loss: 0, jitterMs: 2 })).toBe('good');
    expect(quality({ rttMs: 130, loss: 0, jitterMs: 2 })).toBe('fair');
    expect(quality({ rttMs: 30, loss: 0.2, jitterMs: 2 })).toBe('poor');
    expect(nextBitrate(128_000, 128_000, { sendLoss: 0.2, available: null })).toBe(76_800);
    expect(nextBitrate(64_000, 128_000, { sendLoss: 0, available: null })).toBeGreaterThan(64_000);
    expect(nextBitrate(128_000, 510_000, { sendLoss: 0, available: 100_000 })).toBe(80_000);
    expect(nextBitrate(33_000, 128_000, { sendLoss: 1, available: null })).toBe(MIN_BITRATE);
  });
});

describe('wire', () => {
  it('round trips pitch and rejects junk', () => {
    expect(
      parseData(
        packPitch('b', [
          { t_ms: 1000.4, midi: 60.126, confidence: 0.912, rms_db: -20.4 },
          { t_ms: 1010, midi: null, confidence: 0, rms_db: -80 },
        ]),
      ),
    ).toEqual({
      k: 'p',
      part: 'b',
      f: [
        { t_ms: 1000, midi: 60.13, confidence: 0.91, rms_db: -20 },
        { t_ms: 1010, midi: null, confidence: 0, rms_db: -80 },
      ],
    });
    for (const x of [
      '',
      '{',
      'null',
      '{"k":"p","part":"z","f":[[1,2,3,4]]}',
      '{"k":"lat","ms":-1}',
      '{"k":"st","d":99999,"c":0,"t":0}',
      5,
    ])
      expect(parseData(x)).toBeNull();
  });
  it('validates signals', () => {
    expect(parseSignal('{"t":"hi","s":"a","r":null}')).toEqual({ t: 'hi', s: 'a', r: null });
    for (const x of [
      'x',
      '{"t":"hi"}',
      '{"t":"sdp","s":"a","r":null,"d":{"type":"evil"}}',
      '{"t":"ask","do":"mute"}',
      '{"t":"ask","do":"order","index":2}',
    ])
      expect(parseSignal(x)).toBeNull();
    expect(parseSignal('{"t":"ask","do":"unmute","x":1}')).toEqual({ t: 'ask', do: 'unmute' });
  });
});

describe('ice', () => {
  it('validates addresses', () => {
    expect(validUrls('stun:a.example:3478, stuns:b.example', 'stun')).toBe(true);
    expect(validUrls('http://a', 'stun')).toBe(false);
    expect(validUrls('turn:a?transport=tcp', 'turn')).toBe(true);
    expect(validUrls('', 'turn')).toBe(true);
  });
  it('never contacts outside servers in a local room, prefers the server list online', () => {
    const s = (u: string, c: string | null = null) => ({
        urls: [u],
        username: c && 'u',
        credential: c,
      }),
      info = { ice_servers: [s('stun:info')] };
    expect(iceServers(false, [s('stun:w')], info)).toEqual([]);
    expect(iceServers(true, [s('turn:w', 'p')], info)).toEqual([
      { urls: ['turn:w'], username: 'u', credential: 'p' },
    ]);
    expect(iceServers(true, [], info)).toEqual([{ urls: ['stun:info'] }]);
    expect(iceServers(true, null, { ice_servers: [] })).toEqual([
      { urls: ['stun:stun.cloudflare.com:3478'] },
    ]);
    // Skip a TURN server given to a guest without a username and password, or the browser throws an
    // error.
    expect(managedIce([s('turn:w')], { ice_servers: [s('turn:w'), s('stun:info')] })).toEqual([
      { urls: ['stun:info'] },
    ]);
    expect(toServers({ stun: 'bad', turn: 'turn:t:1', username: 'u', credential: 'c' })).toEqual([
      { urls: ['turn:t:1'], username: 'u', credential: 'c' },
    ]);
  });
});
