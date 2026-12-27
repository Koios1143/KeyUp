import { t } from '../i18n';
import { rtc } from '../rtc';
import { isOnline } from '../rtc/topology';
import { room } from './room.svelte';
import { session } from './session.svelte';
import { toast } from './toast.svelte';

/** 這個畫面就開在主機上：桌面程式的視窗，或主機自己的瀏覽器。示範模式加 ?elsewhere 當成別的裝置。 */
export const onHost =
  import.meta.env.MODE === 'mock'
    ? !new URLSearchParams(globalThis.location?.search).has('elsewhere')
    : 'karaDesktop' in globalThis ||
      /^(localhost|127(\.\d+){3}|\[::1\]|.*\.localhost)$/.test(globalThis.location?.hostname ?? '');
/** 演唱的聲音從另一台電腦（主機）的喇叭出來，這台裝置不會有聲音。線上房間的每個人都用自己的裝置播放。 */
export const soundElsewhere = () => !onHost && !!session.info?.native_audio && !isOnline(room.room);
/** 主機的名稱；還沒取過名字時只說「主機」，不然會像是在說這個程式。 */
export const hostName = () => {
  const n = session.info?.host_name?.trim();
  return n && n !== 'KeyUp' ? n : t('common.host');
};
/** 選歌頁要不要停下試聽：主機在播歌或即將開始。聲音從主機出來時，其他裝置用自己的喇叭試聽，不會蓋過演唱；但是麥克風開著時會收進去，所以要停。 */
export const hushPreview = () =>
  !!room.current &&
  (!!room.transport?.playing || room.room?.phase === 'ready') &&
  !(soundElsewhere() && rtc.mic !== 'on');
/**
 * 一台電腦同時只有一個聲音：主機在播歌時，開在主機上的畫面不播試聽、錄音或編輯器的聲音，正在播的也停下來。
 * 其他裝置有自己的喇叭，不受影響。
 */
class Quiet {
  private stops = new Set<() => void>();
  private other =
    typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel('kara-sound');
  /** 這個畫面在線上房間時，主機的房間是不是還在播歌。由 `away` 更新。 */ behind = $state(false);
  readonly on = $derived(
    onHost &&
      (isOnline(room.room)
        ? this.behind
        : !!room.current &&
          room.room?.phase === 'singing' &&
          !!room.transport?.playing &&
          (!!session.info?.native_audio ||
            !!room.room?.members.some((m) => m.connected && m.kind === 'stage'))),
  );
  constructor() {
    if (this.other) this.other.onmessage = () => this.all();
  }
  /** 開始播放前呼叫。回傳 false 時不要播放；`stop` 會在主機開始播歌，或別的地方開始出聲時被呼叫。 */
  ask(stop: () => void) {
    if (this.on) {
      toast(t('common.host_playing'));
      return false;
    }
    this.take(stop);
    return true;
  }
  take(stop: () => void) {
    for (const f of this.stops)
      if (f !== stop) {
        this.stops.delete(f);
        f();
      }
    this.stops.add(stop);
    this.other?.postMessage(1);
  }
  /** 播完或停止後呼叫。 */
  done(stop: () => void) {
    this.stops.delete(stop);
  }
  private all() {
    const l = [...this.stops];
    this.stops.clear();
    for (const f of l) f();
  }
  watch() {
    if (this.on) this.all();
  }
}
export const quiet = new Quiet();
/** 使用者自己按了播放，還是不能試聽的原因：這台就是正在播歌的主機，或麥克風開著（試聽會被收進去）。 */
export const noListening = (): 'host' | 'mic' | null =>
  quiet.on ? 'host' : rtc.mic === 'on' ? 'mic' : null;
