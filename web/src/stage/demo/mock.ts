/**
 * Demo mode of the stage: simulates the server flow (preparation, singing, results, next song) in
 * the browser. Called by src/dev/mock.ts.
 */
import type {
  ClientMessage,
  Performance,
  Profile,
  QueueItem,
  RelayOrder,
  Song,
} from '@/lib/api/types';
import { room } from '@/lib/state/room.svelte';
import { socket } from '@/lib/state/socket';
import { simulated } from './sim';
import { togetherMock } from './together';
import { EACH } from '@/lib/take/plan';
import { realSong } from './real';
import { demoChart, demoSong, demoStems } from './song';

const Q = new URLSearchParams(location.search),
  here = location.pathname.startsWith('/stage');
/**
 * URL parameters: `phase=idle|ready|singing|result`, `t=seconds` (where to start), `solo`, `four`,
 * `eight`, `empty`, `long`, `nochart`, `broken`, `hold` (do not start automatically), `relay`,
 * `mic` (score with a real microphone), `simple` (simple mode, line timing), `plain` (simple mode,
 * plain-text lyrics), `unscored` (not scored this time), `noart` (no cover or video, so the
 * slideshow backgrounds are used), `badart` (cover and video both fail to load), `clip=URL` (the
 * song's own video), `mirror` (this is a second stage that only shows lyrics), `ace` (the first
 * singer is almost always on pitch), `real=folder URL` (use a real song with invented lyrics, see
 * real.ts).
 */
export function stageMock({
  songs,
  profiles,
  performances,
}: {
  songs: Song[];
  profiles: Profile[];
  performances: Performance[];
}) {
  const real = here && Q.get('real') ? realSong(Q.get('real')!) : null,
    chart = real?.chart ?? demoChart(),
    song = real?.song ?? demoSong(songs[0]);
  let stems: Promise<void> | null = real ? Promise.resolve() : null;
  const load = () =>
    (stems ??= demoStems(chart).then((b) => {
      for (const [k, v] of Object.entries(b).filter(([k]) => !simple || k === 'instrumental'))
        song.stems[simple ? 'original' : k] = {
          path: URL.createObjectURL(v),
          mime: 'audio/wav',
          bytes: v.size,
          gain_db: 0,
        };
    }));
  if (here && Q.has('long')) {
    song.title = '一百零八層樓之間仍然亮著的那一盞走廊燈';
    song.artist = '林曉東與小島樂團合唱並由許多朋友協力演出';
  }
  if (here && Q.has('solo')) song.parts = 1;
  if (here && Q.has('noart')) song.cover = null;
  if (here && Q.get('clip'))
    song.video = { path: Q.get('clip')!, mime: 'video/mp4', bytes: 3, gain_db: 0 };
  if (here && Q.has('badart')) {
    song.cover = { path: 'data:image/jpeg;base64,AAAA', mime: 'image/jpeg', bytes: 3, gain_db: 0 };
    song.video = { path: 'data:video/mp4;base64,AAAA', mime: 'video/mp4', bytes: 3, gain_db: 0 };
  }
  const simple = here && (Q.has('simple') || Q.has('plain')),
    sheet = simple
      ? {
          ...chart,
          notes: [],
          lines: chart.lines
            .filter((l) => !l.background)
            .map((l) => {
              const [a, b] = Q.has('plain') ? [0, 0] : [l.start_ms, l.start_ms];
              return {
                ...l,
                start_ms: a,
                end_ms: b,
                tokens: [
                  {
                    text: l.tokens.map((k) => k.text).join(''),
                    start_ms: a,
                    end_ms: b,
                    confidence: 1,
                  },
                ],
              };
            }),
        }
      : chart;
  if (simple) song.mode = 'simple';
  const api = async (p: string): Promise<unknown> => {
    if (p === '/songs/demo') return song;
    if (p === '/songs/demo/chart') {
      await load();
      return Q.has('nochart') ? { ...chart, lines: [], notes: [] } : sheet;
    }
    if (p === '/songs/demo/leaderboard')
      return room.room?.phase === 'result' || Q.has('phase')
        ? [91.24, 88.6, 79.31, 71.8].map((total, i) => ({
            ...performances[i],
            id: `lb${i}`,
            song_id: 'demo',
            profile_id: profiles[(i + 1) % 3].id,
            score: { ...performances[i].score!, total },
          }))
        : [];
    if (/^\/songs\/[^/]+\/f0$/.test(p)) return p === '/songs/demo/f0' ? (real?.f0 ?? null) : null;
    return undefined;
  };
  /**
   * Add `relay` to the URL: relay mode. The server computes the real assignment; here singers take
   * turns by line count.
   */
  const planOf = (order: RelayOrder, n: number) => {
    let k = -1;
    return chart.lines
      .map((l) => {
        if (!l.background) k++;
        return EACH[Math.floor(Math.max(0, k) / (order === 'section' ? 4 : 1)) % n];
      })
      .join('');
  };
  /** Returns whether the demo server takes over. */
  const start = () => {
    if (!here) return false;
    const r = room.room!,
      now = () => socket.now(),
      who = Q.has('eight')
        ? [
            ...profiles,
            ...['小晴', 'Leo', '阿凱', '雅婷'].map((name, i): Profile => ({
              ...profiles[i],
              id: `x${i}`,
              name,
              card: { ...profiles[i].card, color: ['#b9e4c9', '#ffb59a', '#d3c4ff', '#f3e29a'][i] },
            })),
          ]
        : Q.has('four')
          ? profiles
          : profiles.slice(0, Q.has('solo') ? 1 : 2);
    const item: QueueItem = {
      id: 'demo',
      song,
      requested_by: profiles[1],
      singers: who.map((p, i) => ({
        part: Q.has('relay') ? EACH[i] : (['a', 'b', 'a', 'b'] as const)[i],
        profile: Q.has('long') ? { ...p, name: '名字特別長的一位歌手朋友' } : p,
      })),
      key: 0,
      rate: 1,
      relay: Q.has('relay') ? { order: 'line', plan: planOf('line', who.length) } : null,
      record: Q.has('record') || Q.has('relay'),
      unrecorded: [],
      job_id: null,
      keep: false,
      reactions: true,
      scoring: !Q.has('unscored') && !simple,
      added_at: Date.now(),
    };
    let timer: ReturnType<typeof setTimeout> | undefined;
    const mix = { instrumental: 0.9, lead: 0.15, backing: 0.5, mic: 1 },
      pos = () => room.position(),
      at = (p: number) => {
        r.transport.position_ms = Math.max(0, p);
        r.transport.at = now();
      },
      live = () => room.room!;
    const ready = () => {
        const x = live();
        x.phase = 'ready';
        x.transport = {
          playing: false,
          position_ms: 0,
          at: now(),
          rate: x.current?.rate ?? 1,
          key: x.current?.key ?? 0,
          mix,
          loop_ms: null,
          fill_in: false,
        };
        clearTimeout(timer);
        if (!Q.has('hold')) timer = setTimeout(sing, 4000);
      },
      sing = () => {
        clearTimeout(timer);
        const x = live();
        x.phase = 'singing';
        x.transport = { ...x.transport, playing: true, position_ms: 0, at: now() };
      };
    const next = () => {
      clearTimeout(timer);
      const x = live();
      x.current = x.queue.shift() ?? null;
      if (x.current) {
        x.current = { ...x.current, song };
        ready();
      } else {
        x.phase = 'idle';
        x.transport = { ...x.transport, playing: false, position_ms: 0 };
      }
    };
    const result = (list: Performance[]) => {
      clearTimeout(timer);
      const x = live();
      if (!list.length) return next();
      x.phase = 'result';
      x.transport = { ...x.transport, playing: false };
      const emit = (type: string, m: object) => {
        for (const f of (
          socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> }
        ).handlers.get(type) ?? [])
          f({ type, ...m });
      };
      emit('result', { performances: list });
      emit('badge_earned', {
        profile: who[0],
        badge: {
          id: 'combo_50',
          name: 'combo_50',
          description: '',
          earned_at: Date.now(),
          progress: 1,
        },
      });
      if (!Q.has('hold')) timer = setTimeout(next, 12000);
    };
    r.members = r.members.map((m, i) => ({ ...m, kind: i ? 'remote' : 'stage' }));
    r.host = Q.has('mirror') ? 'm2' : room.memberId;
    r.current = item;
    if (!r.queue.length)
      r.queue = songs.slice(1, 5).map((x, i) => ({
        ...item,
        id: `d${i}`,
        song: x,
        requested_by: profiles[i % profiles.length],
      }));
    if (Q.has('empty')) r.queue = [];
    if (Q.has('broken')) song.readiness.playable = false;
    r.transport = {
      playing: false,
      position_ms: 0,
      at: now(),
      rate: 1,
      key: 0,
      mix,
      loop_ms: null,
      fill_in: false,
    };
    const phase = Q.get('phase') ?? 'ready',
      t = Number(Q.get('t') ?? 0) * 1000;
    if (phase === 'idle') {
      r.phase = 'idle';
      r.current = null;
    } else if (phase === 'singing') {
      r.phase = 'singing';
      r.transport.playing = true;
      at(t);
      void load().then(() => at(t));
    } else if (phase === 'result' && !Q.has('together')) {
      r.phase = 'result';
      setTimeout(() => result(simulated(chart, item)), 300);
    } else ready();
    if (Q.has('together')) {
      clearTimeout(timer);
      r.transport = {
        playing: false,
        position_ms: 0,
        at: now(),
        rate: 1,
        key: 0,
        mix,
        loop_ms: null,
        fill_in: false,
      };
      const say = togetherMock({
          profiles,
          item,
          queue: songs.slice(1, 5).map((x, i) => ({ ...item, id: `d${i}`, song: x })),
          simulate: (i) => simulated(chart, i),
        }),
        keep = room.send.bind(room);
      room.send = (m: ClientMessage) => {
        if (['set_mix', 'set_fill_in', 'set_guide_voice'].includes(m.type)) keep(m);
        else say(m);
      };
      return true;
    }
    room.send = (m: ClientMessage) => {
      const x = live(),
        tr = x.transport;
      switch (m.type) {
        case 'play':
          if (x.phase === 'ready') sing();
          else if (x.phase === 'singing') {
            at(pos());
            tr.playing = true;
          } else next();
          break;
        case 'pause':
          clearTimeout(timer);
          if (x.phase === 'singing') {
            at(pos());
            tr.playing = false;
          }
          break;
        case 'restart':
          clearTimeout(timer);
          tr.loop_ms = null;
          sing();
          break;
        case 'skip':
        case 'dismiss_result':
          next();
          break;
        case 'seek':
          at(m.position_ms);
          break;
        case 'position':
          if (x.phase === 'singing' && Math.abs(m.position_ms - pos()) > 60) {
            tr.position_ms = m.position_ms;
            tr.at = now();
          }
          break;
        case 'set_key':
          tr.key = m.key;
          if (x.current) x.current.key = m.key;
          break;
        case 'set_rate':
          at(pos());
          tr.rate = m.rate;
          if (x.current) x.current.rate = m.rate;
          break;
        case 'set_mix':
          tr.mix = m.mix;
          break;
        case 'set_loop':
          tr.loop_ms = m.loop_ms;
          break;
        case 'set_fill_in':
          tr.fill_in = m.on;
          break;
        case 'finished':
          if (x.phase === 'singing')
            result(
              m.result.length
                ? m.result
                : Q.has('mic') || !x.current?.scoring
                  ? []
                  : simulated(chart, x.current),
            );
          break;
        case 'update_item':
          if (x.current?.id === m.item_id) {
            if (m.singers) x.current.singers = m.singers;
            if (m.scoring !== null) x.current.scoring = m.scoring;
          }
          break;
        case 'set_relay':
          if (x.current?.id === m.item_id) {
            x.current.relay = m.relay && {
              ...m.relay,
              plan: m.relay.plan || planOf(m.relay.order, x.current.singers.length),
            };
            x.current.record = !!m.relay || x.current.record;
          }
          break;
        case 'set_record': {
          const c = x.current;
          if (c?.id !== m.item_id) break;
          if (m.profile_id)
            c.unrecorded = m.on
              ? c.unrecorded.filter((p) => p !== m.profile_id)
              : [...c.unrecorded, m.profile_id];
          else c.record = m.on;
          break;
        }
        case 'make_main_stage':
          x.host = room.memberId;
          break;
        case 'enqueue': {
          const s = m.song_id === song.id ? song : songs.find((y) => y.id === m.song_id);
          if (s) x.queue.push({ ...item, id: `q${Date.now()}`, song: s });
          break;
        }
        case 'dequeue':
          x.queue = x.queue.filter((q) => q.id !== m.item_id);
          break;
      }
    };
    return true;
  };
  return { api, start };
}
