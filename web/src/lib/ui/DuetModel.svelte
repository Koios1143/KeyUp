<script lang="ts">
  import { ApiFail } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { duetModels } from '@/lib/state/duet.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from './Button.svelte';
  import { bytes } from './format';

  /**
   * Looks like a duet but there is no model yet that can separate the two singers. `onredo`
   * reprocesses a finished song; without it the song is still importing.
   */
  let {
    id,
    onredo,
    disabled = false,
  }: { id: string; onredo?: () => void; disabled?: boolean } = $props();
  const m = $derived(duetModels.find(id));
  let asked = $state(false);
  $effect(() => duetModels.watch());
  async function get() {
    asked = true;
    try {
      await duetModels.get(id);
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    asked = false;
  }
</script>

{#if m}
  <div class="d" role="status">
    {#if m.state === 'ready'}<p>{t(onredo ? 'editor.duet.ready' : 'editor.duet.ready_import')}</p>
      {#if onredo}<Button {disabled} onclick={onredo}>{t('editor.duet.redo')}</Button>{/if}
    {:else if m.state === 'downloading'}<p>
        {t('editor.duet.getting', { p: Math.round(m.progress * 100) })}
      </p>
    {:else}<p>
        {t('editor.duet.maybe')}{#if m.state === 'failed'}<small class="bad">
            {t('editor.duet.failed')}
          </small>{:else if !m.commercial_use}<small>
            {m.license === 'unspecified' ? t('editor.duet.unlicensed') : t('editor.duet.personal')}
          </small>{/if}
      </p>
      {#if session.isOwner}<Button busy={asked} onclick={get}>
          {t('editor.duet.get', { size: bytes(m.bytes) })}
        </Button>{:else}<p class="dim">{t('editor.duet.owner')}</p>{/if}{/if}
  </div>
{/if}

<style>
  .d {
    display: grid;
    justify-items: start;
    gap: 10px;
  }
  p {
    max-width: 62ch;
  }
  small {
    display: block;
    margin-top: 2px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .bad {
    color: var(--warn);
  }
</style>
