<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { today } from './format';
  import { queue } from './state.svelte';

  /** Save the queue or performance history as a playlist. */
  let { history, onclose }: { history: boolean; onclose: () => void } = $props();
  let name = $state(
      untrack(() =>
        t(history ? 'queue.save_name_history' : 'queue.save_name_queue', { d: today() }),
      ),
    ),
    busy = $state(false),
    saved = $state<string | null>(null),
    failed = $state(false),
    form = $state<HTMLFormElement>();
  $effect(() => {
    const i = form?.querySelector('input');
    i?.focus();
    i?.select();
  });
  async function save(e: SubmitEvent) {
    e.preventDefault();
    const n = name.trim();
    if (!n || busy) return;
    busy = true;
    failed = false;
    saved = await queue.save(n, history);
    failed = !saved;
    busy = false;
  }
</script>

{#if saved}
  <div class="done" role="status">
    <p>{t('queue.saved', { name: name.trim() })}</p>
    <div>
      <Button href="/playlists/{saved}">{t('queue.open_list')}</Button><Button
        variant="ghost"
        onclick={onclose}
      >
        {t('common.close')}
      </Button>
    </div>
  </div>
{:else}
  <form bind:this={form} onsubmit={save}>
    <Field
      label={t('queue.save_name')}
      bind:value={name}
      maxlength={80}
      autocomplete="off"
      error={failed ? t('queue.save_failed') : null}
    />
    <div>
      <Button variant="primary" type="submit" {busy} disabled={!name.trim()}>
        {busy ? t('queue.saving') : t('common.save')}
      </Button><Button variant="ghost" onclick={onclose}>{t('common.cancel')}</Button>
    </div>
  </form>
{/if}

<style>
  form,
  .done {
    display: grid;
    gap: 14px;
    padding: 12px 0 20px;
  }
  form > :global(div:last-child),
  .done > div {
    display: flex;
    gap: 8px;
  }
</style>
