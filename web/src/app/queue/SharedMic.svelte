<script lang="ts">
  import type { SingerSlot } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { shareMic, sharesMic } from './queue';
  /** 「共用一支麥克風」。兩位以上演唱、而且主機有麥克風時才需要。 */
  let {
    singers,
    relay = false,
    disabled = false,
    onchange,
  }: {
    singers: SingerSlot[];
    /** 接力時照句子分開計分 */ relay?: boolean;
    disabled?: boolean;
    onchange: (s: SingerSlot[]) => void;
  } = $props();
  const all = $derived(!!room.room?.shared_mic),
    show = $derived(
      room.room?.mode === 'local' &&
        singers.length > 1 &&
        (all || room.room.mics.some((m) => m.enabled)),
    );
  function set(on: boolean) {
    const next = shareMic($state.snapshot(singers) as SingerSlot[], on, room.room?.mics ?? []);
    if (next) onchange(next);
  }
</script>

{#if show}<Toggle
    checked={all || sharesMic(singers)}
    disabled={disabled || all}
    label={t('queue.share_mic')}
    hint={t(
      all ? 'queue.share_mic_host' : relay ? 'queue.share_mic_relay' : 'queue.share_mic_hint',
    )}
    onchange={set}
  />{/if}
