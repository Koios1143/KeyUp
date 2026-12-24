<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { keyText } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { askAdd } from './ask.svelte';

  /** 剛出現時不接受確認：連點兩下或按住 Enter 不會直接點下去。 */
  const SETTLE = 300;
  let open = $state(false), always = $state(false), shown = $state.raw(askAdd.now), since = 0, foot = $state<HTMLElement>();
  $effect(() => { const a = askAdd.now; if (a) { shown = a; always = false; open = true; since = performance.now(); } else open = false; });
  $effect(() => { if (!open && askAdd.now) askAdd.no(); });
  $effect(() => { if (open) foot?.querySelector<HTMLElement>('.go button')?.focus(); });
  const yes = () => { if (performance.now() - since > SETTLE) askAdd.yes(always); };
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div onkeydowncapture={(e) => { if (e.repeat && e.key === 'Enter') e.preventDefault(); }}>
  <Sheet bind:open title={t(shown?.next ? 'queue.ask.next' : 'queue.ask.add')} center>
    {#if shown}
      <div class="song">{#if 'cover' in shown.song}<Cover song={shown.song as never} size={72} />{/if}<span><b>{shown.song.title}</b>{#if shown.song.artist}<small>{shown.song.artist}</small>{/if}{#if shown.key}<small>{t('queue.key_tag', { k: keyText(shown.key) })}</small>{/if}</span></div>
      <label><input type="checkbox" bind:checked={always} />{t('queue.ask.always')}</label>
    {/if}
    {#snippet footer()}<div class="foot" bind:this={foot}><Button onclick={() => (open = false)}>{t('common.cancel')}</Button><span class="go"><Button variant="primary" onclick={yes}>{t(shown?.next ? 'songs.add_next' : 'songs.add')}</Button></span></div>{/snippet}
  </Sheet>
</div>

<style>
  .song { display: flex; align-items: center; gap: 16px; } .song span { min-width: 0; } b { display: block; font-size: var(--t-lg); overflow-wrap: anywhere; } small { display: block; color: var(--ink-2); font-size: var(--t-sm); margin-top: 2px; }
  label { display: flex; align-items: center; gap: 10px; min-height: 44px; margin-top: 14px; color: var(--ink-2); font-size: var(--t-sm); cursor: pointer; } input { width: 18px; height: 18px; accent-color: var(--a); }
  .foot { display: flex; gap: 10px; justify-content: flex-end; width: 100%; }
  @media (max-width: 759px) { .foot > :global(*) { flex: 1; } .go :global(button) { width: 100%; } }
</style>
