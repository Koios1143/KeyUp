/**
 * Demo of "singing together" in an online room: `/stage?together` plus
 * `phase=idle|ready|singing|result`, `watch` (you are watching), `all` (everyone is ready),
 * `t=seconds`, `people=count`, `many` (three more people), `guest` (you are not the room host).
 */
import type { ClientMessage, Member, Performance, Profile, QueueItem, Room } from '@/lib/api/types';
import { rtc } from '@/lib/rtc';
import type { PeerView } from '@/lib/rtc';
import { room } from '@/lib/state/room.svelte';
import { socket } from '@/lib/state/socket';
import { EACH } from '@/lib/take/plan';

const Q = new URLSearchParams(location.search);
type Seat = { ready: boolean; loaded: number; key: number };
const SEATS: Seat[] = [
  { ready: false, loaded: 100, key: -2 },
  { ready: true, loaded: 100, key: 0 },
  { ready: true, loaded: 100, key: -3 },
  { ready: true, loaded: 62, key: 1 },
  { ready: true, loaded: 100, key: 0 },
  { ready: true, loaded: 100, key: 2 },
  { ready: false, loaded: 20, key: 0 },
  { ready: true, loaded: 100, key: 0 },
];
export function togetherMock(o: {
  profiles: Profile[];
  item: QueueItem;
  queue: QueueItem[];
  simulate: (i: QueueItem) => Performance[];
}) {
  const r = room.room!,
    now = () => socket.now(),
    names = ['Mika', '阿哲', '小雨', 'Han', '小晴', 'Leo', '阿凱'],
    tints = ['#ff8fb0', '#ffb35c', '#7fb7ff', '#c9a4ff', '#b9e4c9', '#d3c4ff', '#f3e29a'];
  const me =
      o.profiles.find((p) => p.id === r.members.find((m) => m.id === room.memberId)?.profile?.id) ??
      o.profiles[0],
    cast: Profile[] = [
      me,
      ...names.map((name, i): Profile => ({
        ...o.profiles[1 + (i % (o.profiles.length - 1))],
        id: `n${i}`,
        name,
        avatar: null,
        card: { ...o.profiles[1].card, color: tints[i] },
      })),
    ].slice(0, Q.has('many') ? 8 : Number(Q.get('people') ?? 5));
  const watch = Q.has('watch'),
    seat = (p: Profile, i: number): Member => ({
      id: i ? `t${i}` : room.memberId!,
      kind: 'singer',
      profile: p,
      mic: true,
      connected: true,
      order: i,
      latency_ms: null,
      watching: !i && watch,
      ready: !i && watch ? false : Q.has('all') || SEATS[i].ready,
      loaded: Q.has('all') ? 100 : SEATS[i].loaded,
      key: SEATS[i].key,
    });
  const members = cast.map(seat),
    lin: Member = {
      ...seat(
        {
          ...o.profiles[2],
          id: 'nw',
          name: '小林',
          avatar: null,
          card: { ...o.profiles[2].card, color: '#d8dc7a' },
        },
        1,
      ),
      id: 'tw',
      order: 9,
      watching: true,
      ready: false,
    };
  const singers = members
      .filter((m) => !m.watching)
      .map((m, i) => ({ part: EACH[i], profile: m.profile, member_id: m.id, mic_id: null })),
    song: QueueItem = {
      ...o.item,
      singers,
      requested_by: cast[1],
      record: true,
      unrecorded: [],
      relay: null,
    };
  const totals = [259.2, 271.4, 264.9, 241, 88.6, 150, 120.4, 60];
  Object.assign(r, {
    is_local: false,
    code: '482715',
    name: '週末歌房',
    mode: 'together',
    host: Q.has('guest') ? 't1' : room.memberId,
    members: [...members, lin],
    round: 4,
    starts_at: null,
    tonight: cast
      .map((p, i) => ({ profile: p, total: totals[i], songs: 3, rank: 0, was: null }))
      .sort((a, b) => b.total - a.total)
      .map((s, i) => ({ ...s, rank: i + 1 })),
  } satisfies Partial<Room>);
  r.queue = o.queue.map((q, i) => ({ ...q, requested_by: cast[i % cast.length] }));
  r.party = { ...r.party, show_result_ms: 12000 };
  const tr = r.transport,
    at = (p: number) => {
      tr.position_ms = p;
      tr.at = now();
    };
  let timer: ReturnType<typeof setTimeout> | undefined;
  const emit = (type: string, m: object) => {
      for (const f of (
        socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> }
      ).handlers.get(type) ?? [])
        f({ type, ...m });
    },
    x = () => room.room!;
  const sing = (t = 0) => {
    x().phase = 'singing';
    x().starts_at = null;
    x().transport.playing = true;
    x().transport.position_ms = t;
    x().transport.at = now();
  };
  const ready = () => {
      x().phase = 'ready';
      x().starts_at = null;
      x().transport.playing = false;
    },
    check = () => {
      clearTimeout(timer);
      const c = x(),
        l = c.members.filter((m) => !m.watching);
      if (c.phase === 'ready' && l.length && l.every((m) => m.ready && m.loaded === 100)) {
        c.starts_at = now() + 4000;
        timer = setTimeout(sing, 4000);
      } else c.starts_at = null;
    };
  const result = () => {
    const c = x(),
      list = o.simulate(c.current!);
    list.forEach((p, i) => {
      if (p.score)
        p.score = {
          ...p.score,
          total: [90.52, 86.5, 93.24, 86.03, 79.9, 84.2, 77.31, 81.6][i],
          rank: (['ss', 's', 'ss', 's', 'aa', 'aaa', 'aa', 'aaa'] as const)[i],
        };
    });
    c.phase = 'result';
    c.transport.playing = false;
    const old = c.tonight;
    c.tonight = old
      .map((s) => ({
        ...s,
        was: s.rank,
        total: s.total + (list.find((p) => p.profile_id === s.profile.id)?.score?.total ?? 0),
      }))
      .sort((a, b) => b.total - a.total)
      .map((s, i) => ({ ...s, rank: i + 1 }));
    emit('result', { performances: list });
  };
  const next = () => {
    const c = x(),
      q = c.queue.shift();
    if (!q) {
      c.phase = 'idle';
      c.current = null;
      return;
    }
    c.current = { ...song, id: q.id, song: q.song, requested_by: q.requested_by };
    c.round++;
    for (const m of c.members) Object.assign(m, { ready: false, loaded: 100, key: 0 });
    ready();
  };
  r.current = song;
  const phase = Q.get('phase') ?? 'ready';
  if (phase === 'idle') {
    r.phase = 'idle';
    r.current = null;
    r.queue = [];
  } else if (phase === 'singing') sing(Number(Q.get('t') ?? 0) * 1000);
  else if (phase === 'result') {
    r.phase = 'singing';
    setTimeout(result, 400);
  } else {
    ready();
    check();
  }
  // While watching, demonstrate each singer's volume.
  setTimeout(() => {
    const v = (m: Member): PeerView => ({
      id: m.id,
      profile: m.profile ?? null,
      source: 'singer',
      state: 'connected',
      quality: 'good',
      rttMs: 22,
      latencyMs: 71,
      loss: 0,
      relay: false,
      level: 0,
      muted: false,
      audible: true,
      late: 0,
    });
    if (watch) rtc.peers = members.slice(1).map(v);
    setInterval(() => {
      rtc.peers.forEach((p, i) => (p.level = 0.35 + 0.6 * Math.abs(Math.sin(now() / 130 + i * 2))));
    }, 100);
  }, 600);
  return (m: ClientMessage) => {
    const c = x(),
      self = c.members.find((y) => y.id === room.memberId)!;
    switch (m.type) {
      case 'set_member':
        if (m.ready != null) self.ready = m.ready;
        if (m.watching != null && c.phase !== 'singing') {
          self.watching = m.watching;
          self.ready = false;
          c.current!.singers = c.members
            .filter((y) => !y.watching)
            .map((y, i) => ({ part: EACH[i], profile: y.profile, member_id: y.id, mic_id: null }));
        } else if (m.watching != null) self.watching = m.watching;
        if (m.loaded != null) self.loaded = m.loaded;
        check();
        break;
      case 'set_key':
        self.key = m.key;
        break;
      case 'set_record':
        c.current!.unrecorded = m.on ? [] : [self.profile!.id];
        break;
      case 'play':
        if (c.phase === 'singing') {
          at(room.position());
          c.transport.playing = true;
        } else sing();
        break;
      case 'pause':
        at(room.position());
        c.transport.playing = false;
        break;
      case 'restart':
        sing();
        break;
      case 'seek':
        at(m.position_ms);
        c.transport.position_ms = m.position_ms;
        break;
      case 'skip':
      case 'dismiss_result':
        next();
        break;
      case 'finished':
        if (c.phase === 'singing') result();
        break;
      case 'set_rate':
        c.transport.rate = m.rate;
        break;
      case 'set_mode':
        c.mode = m.mode;
        break;
      case 'enqueue': {
        const q = o.queue.find((y) => y.song.id === m.song_id) ?? o.queue[0];
        c.queue.push({ ...q, id: `q${Date.now()}`, requested_by: self.profile });
        if (c.phase === 'idle') next();
        break;
      }
    }
  };
}
