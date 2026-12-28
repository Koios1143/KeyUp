<script lang="ts">
  import { api, ApiFail, type ImportJob, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { MARKS, markOf, saidOf, type DuetMark } from './duet';

  /**
   * The user decides whether this song is a duet. After a change, alignment and the pitch guide
   * must be regenerated.
   */
  let {
    open = $bindable(false),
    song,
    onstart,
  }: { open?: boolean; song: Song; onstart: (j: ImportJob) => void } = $props();
  let mark = $state<DuetMark>('auto'),
    busy = $state(false);
  $effect(() => {
    if (open) mark = markOf(song.duet);
  });
  async function apply() {
    busy = true;
    try {
      await api.patchSong(song.id, { duet: saidOf(mark) });
      const j = await api.reprocess(song.id, ['align', 'melody']);
      open = false;
      onstart(j);
      toast(t('editor.info.redo.started'));
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    busy = false;
  }
</script>

<Sheet bind:open title={t('editor.duet.title')} center>
  <Segmented
    label={t('editor.duet.title')}
    bind:value={mark}
    options={MARKS.map((m) => ({ value: m, label: t(`editor.duet.${m}`) }))}
  />
  <p>{t(`editor.duet.${mark}_h`)}</p>
  <p class="warn">{t('editor.info.redo.warn')}</p>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" {busy} disabled={mark === markOf(song.duet)} onclick={apply}>
      {t('editor.duet.apply')}
    </Button>{/snippet}
</Sheet>

<style>
  p {
    margin-top: 14px;
    max-width: 48ch;
  }
  .warn {
    color: var(--warn);
    font-size: var(--t-sm);
  }
</style>
