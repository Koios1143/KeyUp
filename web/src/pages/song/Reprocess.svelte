<script lang="ts">
  import { go } from '@/app/router.svelte';
  import { api, ApiFail, type ImportJob, type Song, type Stage } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import WrongLyrics from './WrongLyrics.svelte';

  let {
    open = $bindable(false),
    song,
    onstart,
  }: { open?: boolean; song: Song; onstart: (j: ImportJob) => void } = $props();
  /**
   * Selecting these replaces manual edits. New lyrics are always timed again. The video and
   * audio cannot be downloaded again on their own; the song must be imported again.
   */
  const REPLACES: Stage[] = ['align', 'melody'],
    STAGES = ['separate', 'lyrics', 'align', 'melody'] as const satisfies Stage[];
  let on = $state<Stage[]>([]),
    busy = $state(false);
  $effect(() => {
    if (open) on = [];
  });
  async function start() {
    busy = true;
    try {
      const j = await api.reprocess(
        song.id,
        STAGES.filter((s) => on.includes(s)),
      );
      open = false;
      onstart(j);
      toast(t('editor.info.redo.started'), 'info', {
        label: t('editor.info.redo.view'),
        run: () => go('/import'),
      });
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    busy = false;
  }
</script>

<Sheet bind:open title={t('editor.info.reprocess')} center>
  <p class="dim">{t('editor.info.redo.text')}</p>
  <ul>
    {#each STAGES as s (s)}<li>
        <label>
          <input type="checkbox" value={s} bind:group={on} />{t(`editor.info.redo.${s}`)}
        </label>
      </li>{/each}
  </ul>
  {#if on.includes('lyrics')}<p class="warn">{t('editor.info.redo.warn_lyrics')}</p>{/if}
  {#if on.some((s) => REPLACES.includes(s))}<p class="warn">{t('editor.info.redo.warn')}</p>{/if}
  <div class="wrong">
    <p class="dim">{t('editor.wrong.lead')}</p>
    <WrongLyrics {song} />
  </div>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" {busy} disabled={!on.length} onclick={start}>
      {t('editor.info.redo.start')}
    </Button>{/snippet}
</Sheet>

<style>
  .wrong {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  ul {
    margin: 14px 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 46px;
    font-weight: 700;
    cursor: pointer;
  }
  .warn {
    color: var(--warn);
  }
  input {
    appearance: none;
    flex: none;
    width: 24px;
    height: 24px;
    margin: 0;
    border: 2px solid var(--ink-3);
    border-radius: 7px;
    cursor: inherit;
  }
  input:checked {
    border-color: var(--accent);
    background: var(--accent);
  }
  input:checked::after {
    content: '';
    display: block;
    width: 6px;
    height: 12px;
    margin: 1px auto;
    border: solid var(--on-accent);
    border-width: 0 3px 3px 0;
    rotate: 45deg;
  }
</style>
