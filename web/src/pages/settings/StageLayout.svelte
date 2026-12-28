<script lang="ts">
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { resolve, type Layout, type Shape } from '@/stage/ui/layout';
  import LayoutEditor from '@/stage/ui/LayoutEditor.svelte';
  import Row from './Row.svelte';
  /**
   * The same layout editor as on the stage, reading and writing the same `stage.items`. As on the
   * stage, portrait and landscape each have their own.
   */
  let W = $state(1),
    H = $state(1),
    el = $state<HTMLDialogElement>(),
    open = $state(false),
    layout = $state<Layout>();
  const ui = $derived(prefs.ui),
    shape = $derived<Shape>({
      portrait: H > W,
      layout: ui.lyrics.layout,
      laneHeight: ui.pitch.height,
      raise: ui.stage.backdrop === 'video' && ui.stage.subtitles === 'raise',
    });
  $effect(() => {
    if (open) layout = resolve($state.snapshot(prefs.ui.stage.items), shape);
  });
  $effect(() => {
    if (open) el?.showModal();
    else el?.close();
  });
</script>

<svelte:window bind:innerWidth={W} bind:innerHeight={H} />
<Row id="stage_layout">
  <Button onclick={() => (open = true)}>{t('settings.look.arrange')}</Button>
</Row>
<dialog bind:this={el} aria-label={t('stage.layout.title')} onclose={() => (open = false)}>
  {#if open && layout}<p>
      {t(shape.portrait ? 'settings.look.arrange_tall' : 'settings.look.arrange_wide')}
    </p>
    <LayoutEditor
      bind:layout={() => layout!, (v) => (layout = v)}
      {shape}
      onclose={() => (open = false)}
    />{/if}
</dialog>

<style>
  dialog {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: #0b0b0d;
    color: var(--ink);
    overflow: hidden;
  }
  p {
    position: absolute;
    left: 50%;
    bottom: 3%;
    translate: -50%;
    width: max-content;
    max-width: 90vw;
    text-align: center;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
</style>
