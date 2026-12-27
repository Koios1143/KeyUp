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

/** 與 kara-server rooms/state.rs 相同的規則，只用來提早停用按鈕；真正的判斷在伺服器。 */
export type PartyRule = {
  [K in keyof PartySettings]-?: PartySettings[K] extends PartyLevel ? K : never;
}[keyof PartySettings];
/** 派對規則目前的設定。還不知道時照預設值。 */
export const levelOf = (
  room: Pick<Room, 'party'> | null | undefined,
  rule: PartyRule,
): PartyLevel =>
  room?.party?.[rule] ?? (rule === 'can_once' || rule === 'can_sing' ? 'everyone' : 'members');
/** 房主允許的手機反應。還不知道時照預設值。 */
export const reactionLevel = (room: Pick<Room, 'party'> | null | undefined): ReactionLevel =>
  room?.party?.reactions ?? 'full';
/** 現在能不能送出反應：房主關閉，或正在準備、演唱的人關掉時不能。 */
export const canReact = (room: Room | null | undefined) =>
  !!room &&
  reactionLevel(room) !== 'off' &&
  !((room.phase === 'ready' || room.phase === 'singing') && room.current?.reactions === false);
export type Can = {
  /** 派對規則是否允許這個人。自己點或自己唱的歌另外判斷 */ may: (rule: PartyRule) => boolean;
  /** 點歌、反應、調整自己的麥克風 */ control: boolean;
  /** 播放；準備中與成績畫面會影響別人，限制和 adjust、disrupt 相同 */ play: boolean;
  /** 暫停、速度 */ adjust: boolean;
  /** Key、混音、補原唱。一起唱時只改自己聽到的 */ tune: boolean;
  /** 切歌、重唱、跳段、循環 */ disrupt: boolean;
  /** 成員以上、主機的畫面、線上房間的主持人 */ manage: boolean;
  /** 改模式 */ admin: boolean;
  /** 調整接力順序。演唱者只能在沒有歌曲進行時改自己的 */ order: (m: Member) => boolean;
  remove: (q: QueueItem) => boolean;
  /** 改這首歌的 Key、速度、演唱者等設定 */ edit: (q: QueueItem) => boolean;
  /** 關閉線上房間 */ close: boolean;
  /** 請人離開 */ expel: (m: Member) => boolean;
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
  // 成員在自己裝置上打開的舞台照成員的權限，沒有人登入的舞台才是主機的畫面。
  const top = role === 'owner' || (role === 'guest' && self.kind === 'stage') || host;
  const may = (rule: PartyRule) => {
    const l = levelOf(room, rule);
    return top || l === 'everyone' || (l === 'members' && manage);
  };
  // 一起唱時播放、速度與切歌影響每個人，只有主持人能動；Key 與混音只影響自己，誰都能調。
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
    // 主畫面不是人，不提供請它離開的選項。
    expel: (m) => boss && m.id !== me && m.profile?.role !== 'owner' && m.kind !== 'stage',
  };
}
