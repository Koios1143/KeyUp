<script lang="ts">
  import { RefreshCw } from '@lucide/svelte';
  import { api } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Ask from './Ask.svelte';
  /** 換掉本機房間的房號。所有人的畫面由 room_state 更新。 */
  let { code, ondone }: { code: string; ondone?: (code: string) => void } = $props();
  let open = $state(false),
    busy = $state(false);
  async function renew() {
    busy = true;
    try {
      const r = await api.renewRoomCode(code);
      ondone?.(r.code);
      toast(t('room.renewed', { code: r.code }));
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    busy = false;
  }
</script>

<Button {busy} onclick={() => (open = true)}><RefreshCw size={20} />{t('room.renew')}</Button>
<Ask
  bind:open
  title={t('room.renew_ask')}
  hint={t('room.renew_hint')}
  action={t('room.renew')}
  onyes={renew}
/>
