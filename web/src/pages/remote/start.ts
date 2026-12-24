import type { Room } from '@/lib/api/types';

type R = Pick<Room, 'members' | 'current' | 'queue'> | null;
/** 房間裡有主畫面連著。線上房間的歌手各自開自己的舞台，不算在內。 */
export const stageOn = (r: R) => !!r?.members.some((m) => m.connected && m.kind === 'stage');
/** 沒有歌在播放，也沒有歌在排隊。 */
export const idle = (r: R) => !r?.current && !r?.queue.length;
/** 點歌後這台裝置要不要開舞台。已經有主畫面時不開，否則同一首歌會播放兩次。手機只當遙控。 */
export const opensStage = (r: R, wide: boolean) => wide && idle(r) && !stageOn(r);
/** 按下後會馬上開始唱，而不是排進清單。決定按鈕寫「開始演唱」還是「點歌」。 */
export const startsNow = (r: R, wide: boolean) => idle(r) && (stageOn(r) || wide);
