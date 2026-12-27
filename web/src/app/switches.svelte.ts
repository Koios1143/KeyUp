import { t } from '@/lib/i18n';
import { rtc } from '@/lib/rtc';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';

/** 主機在這個頁面開著時改了功能開關，由 App 啟動一次。只處理不屬於單一頁面的部分，其他地方直接讀 `session.info`。 */
export function watchSwitches() {
  // 關閉麥克風：手機麥克風用到這首歌結束。
  $effect(() => {
    if (session.phoneMic || !rtc.use.phoneMic || room.room?.phase === 'singing') return;
    rtc.stopPhoneMic();
    toast(t('remote.mic.off_by_host'));
  });
  // 手機遙控關閉後沒有連線，收不到重新開啟的通知：回到這個頁面時再問一次。
  $effect(() => {
    if (room.refused !== 'feature_disabled') return;
    const f = () => {
      if (!document.hidden)
        void session.reload().then(() => {
          if (session.info?.features.phone_remote && room.refused === 'feature_disabled')
            room.rejoin();
        });
    };
    document.addEventListener('visibilitychange', f);
    return () => document.removeEventListener('visibilitychange', f);
  });
}
