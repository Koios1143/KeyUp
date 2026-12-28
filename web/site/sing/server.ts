/**
 * Everything the stage asks of a server, answered in the browser: one song, one singer, and
 * playback commands. Pitch detection and scoring are the same WebAssembly the app uses, and the
 * singer's voice never leaves the page.
 */
import { ApiFail, useMock } from '@/lib/api/client';
import type {
  Chart,
  ClientMessage,
  F0Track,
  Performance,
  Profile,
  QueueItem,
  Room,
  Song,
} from '@/lib/api/types';
import { DEFAULT_PREFS, prefs } from '@/lib/state/prefs.svelte';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { trialSong } from './song';

const MEDIA = new URL('../media/', location.href).href,
  SCORES = 'keyup_trial';

const scores = (): Performance[] => {
  try {
    const x = JSON.parse(localStorage.getItem(SCORES) ?? '[]');
    return Array.isArray(x) ? x : [];
  } catch {
    return [];
  }
};
const keep = (l: Performance[]) => {
  try {
    localStorage.setItem(SCORES, JSON.stringify(l.slice(0, 20)));
  } catch {
    /* Private browsing */
  }
};
const missing = () => new ApiFail({ code: 'not_found', message: '', retryable: false }, 404);
const load = async <T>(name: string): Promise<T> => {
  const r = await fetch(MEDIA + name);
  if (!r.ok) throw missing();
  return (await r.json()) as T;
};

export function serve(name: string, noMic: string) {
  const song: Song = trialSong(MEDIA),
    me: Profile = {
      id: 'you',
      name,
      role: 'member',
      bio: '',
      card: { layout: 'banner', color: '#9ccaff', pattern: 'waves', badges: [] },
      has_pin: false,
      pending: false,
      level: 1,
      created_at: 0,
      last_seen_at: 0,
    };
  let chart: Promise<Chart> | null = null,
    f0: Promise<F0Track> | null = null;
  useMock(async (method, url, body) => {
    const p = new URL(url, 'http://x').pathname;
    if (p === `/songs/${song.id}`) return song;
    if (p === `/songs/${song.id}/chart`)
      return structuredClone(await (chart ??= load('chart.json')));
    if (p === `/songs/${song.id}/f0`) return await (f0 ??= load('f0.json'));
    if (p === `/profiles/${me.id}/performances`) return scores();
    if (p === '/me' && method === 'PATCH') return { ...session.me, ...(body as object) };
    throw missing();
  });
  session.info = {
    name: 'KeyUp',
    host_name: 'KeyUp',
    version: '',
    outside: true,
    setup_done: true,
    features: {
      microphone: true,
      phone_mic: false,
      scoring: true,
      video: true,
      phone_remote: false,
      online_rooms: false,
      online_import: false,
      accounts: false,
      guests: false,
      recording: false,
      public_api: false,
      approve_accounts: false,
    },
    urls: [],
    secure_urls: [],
    native_audio: false,
    ice_servers: [],
  };
  session.me = {
    profile: me,
    singer: { guide_level: 0.35, fill_in: false, save_recordings: false, public_scores: false },
    ui: DEFAULT_PREFS,
    favorites: [],
    failed_logins: null,
    pin_weak: false,
  };
  session.ready = true;

  const item: QueueItem = {
      id: 'trial',
      song,
      requested_by: me,
      singers: [{ part: 'a', profile: me }],
      key: 0,
      rate: 1,
      relay: null,
      record: false,
      unrecorded: [],
      job_id: null,
      keep: false,
      reactions: true,
      scoring: true,
      added_at: 0,
    },
    start: Room = {
      id: 'trial',
      code: '',
      is_local: true,
      name: 'KeyUp',
      mode: 'local',
      phase: 'ready',
      host: 'you',
      members: [
        {
          id: 'you',
          kind: 'stage',
          name,
          profile: me,
          mic: true,
          connected: true,
          order: 0,
        } as unknown as Room['members'][number],
      ],
      queue: [],
      current: item,
      history: [],
      queue_locked: false,
      can_undo: false,
      // No countdown: the song starts when the visitor says so, after the microphone is allowed.
      party: {
        fair_queue: true,
        can_skip: 'everyone',
        can_insert: 'everyone',
        can_reorder: 'everyone',
        can_control: 'everyone',
        can_sing: 'everyone',
        can_clear: 'everyone',
        can_lock: 'everyone',
        can_once: 'everyone',
        can_import: 'everyone',
        start_countdown_s: 0,
        host_name: 'KeyUp',
        singer_defaults: { guide_level: 0.35, fill_in: false },
        allow_duplicates: true,
        max_per_person: null,
        max_queue: 1,
        max_list_songs: 1,
        max_song_minutes: 10,
        keep_requests: false,
        autoplay: false,
        show_result_ms: 12000,
        reactions: 'full',
        stage_tuning: 'person',
      },
      transport: {
        playing: false,
        position_ms: 0,
        at: 0,
        rate: 1,
        key: 0,
        // The original singer stays faintly audible, so the song can be followed at first sight.
        mix: { instrumental: 1, lead: 0.25, backing: 0.6, mic: 1 },
        fill_in: false,
      },
      mics: [],
      phone_mics: [],
      feedback: { setting: null, active: [] },
      shared_mic: false,
      round: 0,
      tonight: [],
      revision: 1,
    } as Room;
  room.room = start;
  room.memberId = 'you';
  room.online = true;
  socket.hello.kind = 'stage';
  socket.connect = () => {};
  socket.reconnect = () => {};

  const live = () => room.room!,
    at = (ms: number) => {
      const t = live().transport;
      t.position_ms = Math.max(0, ms);
      t.at = socket.now();
    },
    emit = (type: string, m: object) => {
      const all = (socket as unknown as { handlers: Map<string, Set<(m: unknown) => void>> })
        .handlers;
      for (const f of all.get(type) ?? []) f({ type, ...m });
    },
    sing = () => {
      const r = live();
      r.phase = 'singing';
      r.transport = { ...r.transport, playing: true };
      at(0);
    };
  /**
   * The song waits for the answer to the browser's microphone question. Refused once, the screen
   * explains how to allow it, and starting again sings without a score.
   */
  let asking = false,
    refused = false;
  const begin = async () => {
    if (asking) return;
    asking = true;
    const why = await (navigator.mediaDevices?.getUserMedia({ audio: true }).then(
      (s) => {
        for (const t of s.getTracks()) t.stop();
        return null;
      },
      (e: unknown) => (e instanceof DOMException ? e.name : ''),
    ) ?? 'NotFoundError');
    asking = false;
    if (live().phase !== 'ready') return;
    if (why === 'NotAllowedError' && !refused) {
      refused = true;
      return;
    }
    if (why && why !== 'NotAllowedError') toast(noMic);
    sing();
  };
  const finish = (l: Performance[]) => {
    const r = live(),
      before = scores(),
      best = Math.max(0, ...before.map((x) => x.score?.total ?? 0)),
      list = l.map((x) => ({
        ...x,
        profile_id: me.id,
        personal_best: before.length > 0 && (x.score?.total ?? 0) > best,
      }));
    r.phase = 'result';
    r.transport = { ...r.transport, playing: false, loop_ms: null };
    emit('result', { performances: list });
    keep([...list, ...before]);
  };
  room.send = (m: ClientMessage) => {
    const r = live(),
      t = r.transport;
    switch (m.type) {
      case 'play':
        if (r.phase === 'ready') void begin();
        else if (r.phase === 'singing') {
          at(room.position());
          t.playing = true;
        }
        break;
      case 'pause':
        if (r.phase !== 'singing') break;
        at(room.position());
        t.playing = false;
        break;
      case 'restart':
        t.loop_ms = null;
        sing();
        break;
      case 'seek':
        at(m.position_ms);
        break;
      case 'position':
        if (r.phase === 'singing' && Math.abs(m.position_ms - room.position()) > 60)
          at(m.position_ms);
        break;
      case 'set_key':
        t.key = m.key;
        if (r.current) r.current.key = m.key;
        break;
      case 'set_rate':
        at(room.position());
        t.rate = m.rate;
        if (r.current) r.current.rate = m.rate;
        break;
      case 'set_mix':
        t.mix = m.mix;
        break;
      case 'set_loop':
        t.loop_ms = m.loop_ms;
        break;
      case 'set_fill_in':
        t.fill_in = m.on;
        break;
      case 'update_item':
        if (r.current && m.scoring !== null) r.current.scoring = m.scoring;
        break;
      case 'finished':
        if (r.phase === 'singing') finish(m.result);
        break;
      default:
        break;
    }
  };
  // Readings for people who cannot read Japanese; everything stays adjustable under "Appearance".
  const seen = (() => {
    try {
      return !!localStorage.getItem('kara_ui');
    } catch {
      return false;
    }
  })();
  if (!seen) prefs.ui.lyrics.roman = true;
}
