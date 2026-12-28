<script lang="ts">
  import { Smartphone } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import PhoneCard from './PhoneCard.svelte';

  /**
   * Connect a phone as a microphone before singing: scanning opens the microphone page on the
   * phone.
   */
  let { label = false, onopen }: { label?: boolean; onopen?: () => void } = $props();
  let open = $state(false);
  const show = () => {
    open = true;
    onopen?.();
  };
</script>

{#if session.phoneMic}{#if label}<Button variant="ghost" onclick={show}>
      <Smartphone size={20} />{t('stage.phone.open')}
    </Button>{:else}<IconButton label={t('stage.phone.open')} onclick={show}>
      <Smartphone />
    </IconButton>{/if}{/if}

<Sheet bind:open title={t('stage.phone.open')}><PhoneCard /></Sheet>
