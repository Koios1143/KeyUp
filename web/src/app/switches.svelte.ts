import { t } from '@/lib/i18n';
import { rtc } from '@/lib/rtc';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';

/**
 * The host changed a feature switch while this page is open. Started once by App. Handles only what
 * does not belong to a single page; everything else reads `session.info` directly.
 */
export function watchSwitches() {
  // Turning off the microphone: a phone microphone stays in use until this song ends.
  $effect(() => {
    if (session.phoneMic || !rtc.use.phoneMic || room.room?.phase === 'singing') return;
    rtc.stopPhoneMic();
    toast(t('remote.mic.off_by_host'));
  });
  // After the phone remote is turned off there is no connection, so the notice that it is back on
  // never arrives: ask again when returning to this page.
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
