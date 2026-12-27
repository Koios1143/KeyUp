/**
 * Demo data for the room, remote and join pages. Add ?guest, ?online=chain, ?call, ?full, ?nostage,
 * ?phase=result, ?mics, ?simple, ?plain, ?out=room_closed, ?silenced, ?elsewhere or ?phone=live to
 * the URL to see different states.
 */
import type { ClientMessage, Me, Profile, QueueItem, Room, Song } from '@/lib/api/types';
import { ApiFail } from '@/lib/api/client';
import { rtc } from '@/lib/rtc';
import type { DirectState, PeerView } from '@/lib/rtc';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { presetFx } from '@/lib/ui/voice-fx/fx';

const Q = new URLSearchParams(location.search);
/** An online room created in the demo */
let made: Room | null = null;
/** The local room from before switching to the online room */
let home: Room | null = null;
let profiles: Profile[] = [];
const tonight: Profile[] = [];
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Returning undefined passes it on to the original handling. */
export async function roomApi(method: string, path: string, body: unknown): Promise<unknown> {
  if (Q.has('plain') && path.endsWith('/chart'))
    return {
      offset_ms: 0,
      notes: [],
      lines: Array.from({ length: 24 }, (_, i) => ({
        id: `t${i}`,
        start_ms: 0,
        end_ms: 0,
        background: false,
        tokens: [{ text: `沒有時間的示範歌詞第 ${i + 1} 行`, start_ms: 0, end_ms: 0 }],
      })),
    };
  if (
    (path === '/auth/guest' || (path === '/profiles' && !session.me)) &&
    method === 'POST' &&
    Q.has('outside') &&
    (body as { room?: string }).room !== '482715'
  )
    throw new ApiFail({ code: 'room_code_required', message: '', retryable: false }, 403);
  if (path === '/guests' && method === 'GET') return [...tonight];
  if (path === '/guests') {
    const p: Profile = {
      ...profiles[3],
      id: `lg${tonight.length + 1}`,
      name: `訪客 ${tonight.length + 1}`,
    };
    tonight.unshift(p);
    return p;
  }
  if (path.startsWith('/guests/')) {
    const i = tonight.findIndex((p) => path.endsWith(p.id));
    tonight[i] = { ...tonight[i], name: (body as { name: string }).name };
    for (const q of [room.room!.current, ...room.room!.queue])
      for (const s of q?.singers ?? []) if (s.profile?.id === tonight[i].id) s.profile = tonight[i];
    return tonight[i];
  }
  if (path === '/auth/guest' && method === 'GET') return { name: '訪客 1' };
  if (path === '/auth/guest') {
    const name = (body as { name?: string }).name ?? '訪客 1';
    return {
      token: 'mock',
      me: {
        profile: { ...profiles[3], id: `g${Date.now()}`, name },
        singer: { guide_level: 0.2, fill_in: true, save_recordings: false, public_scores: true },
        ui: {},
        favorites: [],
        pin_weak: false,
      } as unknown as Me,
    };
  }
  if (path === '/rooms' && method === 'POST') {
    const b = body as { name: string; mode: Room['mode'] };
    if (Q.has('noroom'))
      throw new ApiFail({ code: 'room_limit', message: '', retryable: false }, 409);
    home = plain(room.room!);
    return (made = {
      ...structuredClone(plain(room.room!)),
      id: 'new',
      code: '583021',
      is_local: false,
      name: b.name,
      mode: b.mode,
      host: 'm1',
      queue: [],
      current: null,
      phase: 'idle',
    });
  }
  if (made && path === `/rooms/${made.code}`) return plain(made);
  if (/^\/rooms\/\w+\/code$/.test(path)) {
    await wait(120);
    const x = room.room!;
    x.code = String(100000 + Math.floor(Math.random() * 900000));
    return plain(x);
  }
  if (path === '/rooms/local/pause') {
    home!.transport.playing = false;
    return null;
  }
  if (path === '/rooms/local') return home ?? { ...plain(room.room!), phase: 'idle' };
  const r = /^\/rooms\/(\w+)$/.exec(path);
  if (r) {
    await wait(120);
    if (r[1] === '0000')
      throw new ApiFail({ code: 'not_found', message: '', retryable: false }, 404);
    if (r[1] === '1111') throw new ApiFail({ code: 'offline', message: '', retryable: true });
    return { ...plain(room.room!), code: r[1] };
  }
  return undefined;
}
const plain = <T>(x: T): T => JSON.parse(JSON.stringify(x));

export function roomSend(m: ClientMessage): boolean {
  const x = room.room;
  if (!x) return false;
  const tr = x.transport,
    now = Date.now(),
    pos = room.position(),
    at = (p: number) => {
      tr.position_ms = p;
      tr.at = now;
    };
  if (m.type === 'play') {
    at(pos);
    tr.playing = true;
    x.phase = 'singing';
  } else if (m.type === 'pause') {
    at(pos);
    tr.playing = false;
  } else if (m.type === 'restart') {
    at(0);
    tr.playing = true;
  } else if (m.type === 'seek') at(m.position_ms);
  else if (m.type === 'set_key') tr.key = m.key;
  else if (m.type === 'set_rate') {
    at(pos);
    tr.rate = m.rate;
  } else if (m.type === 'set_mix') tr.mix = m.mix;
  else if (m.type === 'set_fill_in') tr.fill_in = m.on;
  else if (m.type === 'set_mic_gain' || m.type === 'set_mic_fx' || m.type === 'assign_mic') {
    const c = x.mics.find((y) => y.id === m.mic_id);
    if (c) {
      if (m.type === 'set_mic_gain') c.gain_db = m.gain_db;
      else if (m.type === 'set_mic_fx') c.fx = m.fx;
      else c.profile_id = m.profile_id;
    }
  } else if (m.type === 'sing_now') {
    const me = x.members.find((y) => y.id === room.memberId),
      c = x.current;
    if (me?.profile && c) {
      const s = m.replace ? c.singers.find((y) => y.part === m.replace) : null;
      if (s) Object.assign(s, { profile: me.profile, member_id: me.id });
      else
        c.singers.push({
          part: (['a', 'b', 'c', 'd'] as const)[c.singers.length],
          profile: me.profile,
          member_id: me.id,
          mic_id: x.mics[c.singers.length]?.id ?? null,
        });
    }
  } else if (m.type === 'set_mode') x.mode = m.mode;
  else if (m.type === 'set_feedback_guard') x.feedback.setting = m.on;
  else if (m.type === 'move_item') {
    const i = x.queue.findIndex((q) => q.id === m.item_id),
      [it] = x.queue.splice(i, 1);
    if (it) x.queue.splice(m.index, 0, it);
  } else if (m.type === 'update_item') {
    const q = [x.current, ...x.queue].find((y) => y?.id === m.item_id);
    if (q && m.singers) q.singers = m.singers;
    if (q && m.reactions != null) q.reactions = m.reactions;
  } else if (m.type === 'set_member') {
    const me = x.members.find((y) => y.id === (m.member_id ?? room.memberId));
    if (me && m.mic !== null) me.mic = m.mic;
    if (me && m.order !== null) {
      const l = x.members.filter((y) => y !== me).sort((a, b) => a.order - b.order);
      l.splice(m.order, 0, me);
      l.forEach((y, i) => (y.order = i));
    }
  } else if (m.type === 'set_phone_mic') {
    const p = x.phone_mics.find((y) => y.mic_id === m.mic_id);
    if (p) Object.assign(p, { speaker: m.speaker ?? p.speaker, muted: m.muted ?? p.muted });
  } else if (m.type === 'remove_member') x.members = x.members.filter((y) => y.id !== m.member_id);
  else if (m.type === 'close_room') room.dropped('room_closed');
  else if (m.type === 'signal') return true;
  else return ['reaction', 'set_loop', 'dismiss_result'].includes(m.type);
  return true;
}
export function setupRoom(p: Profile[], me: Me, item: (i: number, who: Profile) => QueueItem) {
  profiles = p;
  const r = room.room!;
  // ?elsewhere: connected from another device, with sound on the host (add ?outside for a different
  // network). ?noonline turns off online rooms, ?noroom makes creation fail, ?stuck cannot reach
  // the new room
  if (Q.has('elsewhere'))
    room.enter = (code) => {
      room.room = null;
      room.refused = null;
      if (code && Q.has('stuck')) return;
      setTimeout(() => {
        if (code && made) {
          const me = r.members.find((m) => m.id === room.memberId)!;
          made.members = [{ ...me, kind: 'singer', order: 0 }];
        }
        room.room = code ? made : r;
      }, 500);
    };
  if (Q.has('guest')) {
    me.profile = p[3];
    room.memberId = 'm4';
  }
  if (Q.has('native'))
    setTimeout(() => {
      if (session.info) session.info.native_audio = true;
    }, 300);
  if (Q.has('voices') && r.current) {
    const f = {
      path: 'x.flac',
      mime: 'audio/flac',
      bytes: 1,
      gain_db: 0,
    } as unknown as Song['stems'][string];
    r.current.song = {
      ...r.current.song,
      stems: {
        ...r.current.song.stems,
        instrumental: f,
        lead: f,
        backing: f,
        vocals: f,
        male: f,
        female: f,
      },
    };
  }
  if (Q.has('simple') && r.current)
    r.current.song = {
      ...r.current.song,
      mode: 'simple',
      stems: { original: { path: '', mime: '', bytes: 0 } as unknown as Song['stems'][string] },
    };
  if (Q.has('mics')) {
    r.mics = ['客廳無線 1', '客廳無線 2', 'USB 麥克風'].map((label, i) => ({
      id: `mic-${i + 1}`,
      device_id: 'x',
      channel: 0,
      label,
      gain_db: i * 2,
      fx: presetFx('karaoke'),
      enabled: true,
      profile_id: null,
    }));
    if (r.current) r.current.singers = [{ ...r.current.singers[0], mic_id: 'mic-1' }];
  }
  if (Q.has('howl')) r.feedback.active = ['mic-1'];
  if (Q.has('noimport')) r.party.can_once = r.party.can_import = 'members';
  if (Q.has('nostage')) r.members = r.members.filter((m) => m.kind !== 'stage');
  if (Q.has('long') && r.current) r.current = item(14, p[2]);
  if (Q.has('pair') && r.current)
    r.current.singers = [2, 1].map((n, i) => ({
      part: (['a', 'b'] as const)[i],
      profile: p[n],
      member_id: `m${n + 1}`,
      mic_id: r.mics[i]?.id ?? null,
    }));
  const phase = Q.get('phase');
  if (phase) {
    r.phase = phase as Room['phase'];
    if (phase !== 'singing') r.transport.playing = false;
  }
  const mode = Q.get('online');
  if (mode !== null) {
    Object.assign(r, {
      is_local: false,
      code: '583021',
      name: '週五晚上',
      mode: mode || 'chain',
      host: 'm1',
    });
    const lat = [null, 48, 96, 210];
    r.members = p.map((x, i) => ({
      id: `m${i + 1}`,
      kind: 'singer',
      profile: x,
      mic: i < 3,
      connected: i < 3 || !Q.has('gone'),
      order: i,
      latency_ms: lat[i],
      ready: false,
      watching: false,
    }));
    if (r.current)
      r.current.singers = r.members.slice(0, 2).map((m, i) => ({
        part: (['a', 'b'] as const)[i],
        profile: m.profile,
        member_id: m.id,
        mic_id: null,
      }));
  }
  // ?phone=live, weak, reconnecting, muted, closed: the phone microphone sends straight to the host
  const phone = Q.get('phone');
  if (phone) {
    const my = room.memberId!,
      set = (muted: boolean) => {
        r.phone_mics = [
          {
            mic_id: `phone-${my}`,
            member_id: my,
            speaker: false,
            muted,
            latency_ms: 38,
            weak: phone === 'weak',
          },
        ];
      };
    rtc['link'].direct = {
      on: () => true,
      open: ({ onstate }) => {
        const s: DirectState = {
          phase: 'connecting',
          error: null,
          latencyMs: null,
          weak: false,
          muted: false,
        };
        onstate(s);
        setTimeout(() => {
          if (phone !== 'closed' && phone !== 'not_local') set(phone === 'muted');
          onstate({
            ...s,
            phase:
              phone === 'closed' || phone === 'not_local'
                ? 'closed'
                : phone === 'reconnecting'
                  ? 'reconnecting'
                  : 'live',
            error: phone === 'closed' ? 'replaced' : phone === 'not_local' ? 'not_local' : null,
            latencyMs: 38,
            weak: phone === 'weak',
            muted: phone === 'muted',
          });
        }, 400);
        return {
          close: () => {
            r.phone_mics = [];
          },
        };
      },
    };
  }
  // ?out=removed_from_room or ?out=room_closed: the screen after being removed or after the room
  // closes
  const out = Q.get('out');
  if (out === 'removed_from_room' || out === 'room_closed')
    setTimeout(() => room.dropped(out), 300);
  if (Q.has('silenced')) setTimeout(() => rtc.setMuted(true, true), 300);
  if (Q.has('call')) {
    rtc.use.call = true;
    rtc.mic = 'on';
    rtc.micLabel = 'USB 麥克風';
    rtc.heardMs = 96;
    rtc.delay = 0;
    const v = (i: number, o: Partial<PeerView>): PeerView => ({
      id: `m${i}`,
      profile: p[i - 1],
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
      ...o,
    });
    rtc.peers = [
      v(2, {}),
      v(3, { quality: 'fair', rttMs: 118, latencyMs: 134, loss: 0.02, muted: true }),
      v(4, { quality: 'poor', rttMs: 290, latencyMs: 238, loss: 0.08, relay: true }),
    ].filter((x) => x.id !== room.memberId);
    setInterval(() => {
      rtc.level = 0.2 + Math.random() * 0.5;
      if (rtc.peers[0]) rtc.peers[0].level = Math.random() * 0.7;
    }, 120);
  }
}
