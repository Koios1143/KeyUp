import { t } from '../i18n';
import { room } from '../state/room.svelte';
import { session } from '../state/session.svelte';
import { openPhoneMic } from '../phone-mic';
import { CLIENT, socket } from '../state/socket';
import { toast } from '../state/toast.svelte';
import { iceServers } from './ice';
import { Rtc } from './rtc.svelte';
import { isOnline } from './topology';

export const rtc = new Rtc({
  room: () => room.room,
  me: () => room.memberId,
  online: () => room.online,
  ice: () => iceServers(isOnline(room.room), room.ice, session.info),
  now: () => socket.now(),
  send: (m) => room.send(m),
  silenced: () => toast(t('room.muted_by_host')),
  stageGone: () => toast(t('remote.mic.stage_gone')),
  onSignal: (fn) => socket.on('signal', (m) => fn(m.from, m.data)),
  become: (kind) => {
    if (socket.hello.kind !== kind) socket.reconnect({ kind });
  },
  direct: {
    on: () => !!session.info?.native_audio && !isOnline(room.room),
    open: ({ stream, onstate }) => openPhoneMic({ stream, client: CLIENT, onstate }),
  },
});
socket.on('pitch', (m) => rtc.fromServer(m));
socket.on('live', (m) => rtc.fromServer(m));

room.ondropped = () => rtc.end();

/**
 * The identity the stage page should use when connecting: in online rooms each plays and sings on
 * their own, while a local room is the main screen.
 */
const kindOf = (local: boolean) => (local ? ('stage' as const) : ('singer' as const));
let guessed = false;
/**
 * While the kind of room is still unknown, use singer (guests can join too), and correct it after
 * the server replies.
 */
export const stageKind = () => {
  guessed = !room.room && room.local === null;
  return kindOf(room.room ? !isOnline(room.room) : (room.local ?? false));
};
socket.on('welcome', (m) => {
  if (!guessed) return;
  guessed = false;
  const kind = kindOf(m.room.is_local);
  if (kind !== socket.hello.kind && socket.hello.kind === 'singer') socket.reconnect({ kind });
});
export { performers, singersOf } from './delays';
export { isOnline };
export type { DirectState, EngineHook, PeerView, PhoneMic, MicState } from './rtc.svelte';
export type { MicError } from './mic';
