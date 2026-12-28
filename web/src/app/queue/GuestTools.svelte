<script lang="ts">
  import { UserPlus } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import type { Profile } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { guests } from './guests.svelte';

  /**
   * "Add guest" and renaming below the singer list. `editing` is the guest being renamed, chosen
   * with the pencil button on the list.
   */
  let {
    editing = $bindable(null),
    full,
    onadd,
  }: { editing?: Profile | null; full: boolean; onadd: (p: Profile) => void } = $props();
  let name = $state('');
  onMount(() => void guests.load());
  $effect(() => {
    name = editing?.name ?? '';
  });
  async function add() {
    const p = await guests.add();
    if (p) onadd(p);
  }
  async function save(e: SubmitEvent) {
    e.preventDefault();
    const p = editing,
      n = name.trim();
    if (p && (!n || n === p.name || (await guests.rename(p.id, n)))) editing = null;
  }
</script>

{#if guests.allowed}
  {#if editing}<form onsubmit={save}>
      <!-- svelte-ignore a11y_autofocus -->
      <Field
        label={t('queue.guest_name')}
        bind:value={name}
        maxlength={24}
        autocomplete="off"
        enterkeyhint="done"
        autofocus
      /><Button type="submit" busy={guests.busy}>{t('common.save')}</Button>
    </form>{/if}
  <div>
    <Button variant="ghost" busy={guests.busy && !editing} disabled={full} onclick={add}>
      <UserPlus size={20} />{t('queue.guest_add')}
    </Button>
  </div>
{/if}

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: end;
    gap: 10px;
    margin-top: 14px;
  }
  form > :global(button) {
    min-height: 48px;
  }
  div {
    margin-top: 10px;
  }
</style>
