import type {
  Member,
  PartyLevel,
  PartySettings,
  QueueItem,
  ReactionLevel,
  Room,
} from '@/lib/api/types';
import { isTogether } from '@/lib/rtc/delays';
import { isOnline } from '@/lib/rtc/topology';

/**
 * The same rules as kara-server rooms/state.rs, used only to disable buttons early; the real
 * decision is made on the server.
 */
export type PartyRule = {
  [K in keyof PartySettings]-?: PartySettings[K] extends PartyLevel ? K : never;
}[keyof PartySettings];
/** The current party rule setting. Uses the default while not yet known. */
export const levelOf = (
  room: Pick<Room, 'party'> | null | undefined,
  rule: PartyRule,
): PartyLevel =>
  room?.party?.[rule] ?? (rule === 'can_once' || rule === 'can_sing' ? 'everyone' : 'members');
/** The phone reactions the owner allows. Uses the default while not yet known. */
export const reactionLevel = (room: Pick<Room, 'party'> | null | undefined): ReactionLevel =>
  room?.party?.reactions ?? 'full';
/**
 * Whether a reaction can be sent now: not when the owner has turned reactions off, or the person
 * preparing or singing has.
 */
export const canReact = (room: Room | null | undefined) =>
  !!room &&
  reactionLevel(room) !== 'off' &&
  !((room.phase === 'ready' || room.phase === 'singing') && room.current?.reactions === false);
export type Can = {
  /**
   * Whether the party rules allow this person. Songs they requested or sing are judged separately
   */
  may: (rule: PartyRule) => boolean;
  /** Request songs, react, adjust their own microphone */
  control: boolean;
  /**
   * Play; preparation and the result screen affect others, so the limits match adjust and disrupt
   */
  play: boolean;
  /** Pause, speed */
  adjust: boolean;
  /**
   * Key, mix, restoring the original vocals. When singing together, changes only what this person
   * hears
   */
  tune: boolean;
  /** Skip, restart, jump between sections, loop */
  disrupt: boolean;
  /** Members and above, the host's screen, the room host of an online room */
  manage: boolean;
  /** Change the mode */
  admin: boolean;
  /** Change the relay order. Singers can only change their own while no song is in progress */
  order: (m: Member) => boolean;
  remove: (q: QueueItem) => boolean;
  /** Change this song's key, speed, singers and other settings */
  edit: (q: QueueItem) => boolean;
  /** Close the online room */
  close: boolean;
  /** Ask someone to leave */
  expel: (m: Member) => boolean;
};
export function permissions(room: Room | null, me: string | null): Can {
  const self = room?.members.find((m) => m.id === me);
  if (!room || !self || self.kind === 'viewer')
    return {
      may: () => false,
      control: false,
      play: false,
      adjust: false,
      tune: false,
      disrupt: false,
      manage: false,
      admin: false,
      order: () => false,
      remove: () => false,
      edit: () => false,
      close: false,
      expel: () => false,
    };
  const role = self.profile?.role ?? 'guest',
    online = isOnline(room),
    host = online && room.host === me;
  const involved = (q: QueueItem | null | undefined) =>
    !!q &&
    ((!!self.profile && q.requested_by?.id === self.profile.id) ||
      q.singers.some(
        (s) => s.member_id === me || (!!self.profile && s.profile?.id === self.profile.id),
      ));
  const manage = role !== 'guest' || self.kind === 'stage' || host;
  const admin = online ? role === 'owner' || host : manage,
    boss = role === 'owner' || room.host === me;
  // A stage opened by a member on their own device has member permissions; only a stage with no one
  // signed in counts as the host's screen.
  const top = role === 'owner' || (role === 'guest' && self.kind === 'stage') || host;
  const may = (rule: PartyRule) => {
    const l = levelOf(room, rule);
    return top || l === 'everyone' || (l === 'members' && manage);
  };
  // When singing together, playback, speed and skipping affect everyone, so only the room host can
  // control them; key and mix affect only yourself, so anyone can adjust them.
  const together = isTogether(room),
    adjust = together ? admin : may('can_control') || involved(room.current),
    disrupt = together ? admin : may('can_skip') || involved(room.current),
    between = room.phase === 'idle' || room.phase === 'result';
  return {
    may,
    control: true,
    play: room.phase === 'idle' || (room.phase === 'result' ? disrupt : adjust),
    adjust,
    tune: together || adjust,
    manage,
    disrupt,
    admin,
    order: (m) =>
      admin || (between && m.id === me && (self.kind === 'stage' || self.kind === 'singer')),
    remove: (q) => involved(q) || may('can_clear'),
    edit: (q) => involved(q) || may('can_control'),
    close: online && admin,
    // The main screen is not a person, so there is no option to ask it to leave.
    expel: (m) => boss && m.id !== me && m.profile?.role !== 'owner' && m.kind !== 'stage',
  };
}
