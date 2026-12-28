<script lang="ts">
  import { AudioLines, Gauge, KeyboardMusic, Pause, Play, Repeat, Square } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import type { Do } from './actions';
  import * as L from './lyrics';
  import { RATES } from './player.svelte';
  import type { Editor } from './store.svelte';
  import { stamp } from './time';

  let { ed, run, compact = false }: { ed: Editor; run: Do; compact?: boolean } = $props();
  const p = $derived(ed.player);
  let w = $state(1000),
    source = $derived(p.source),
    offset = $derived(ed.doc.offset_ms);
</script>

<div class={['t', { compact }]} bind:clientWidth={w}>
  <IconButton
    solid
    label={p.playing ? t('common.pause') : t('common.play')}
    disabled={!p.sources.length}
    onclick={() => run('play')}
  >
    {#if p.playing}<Pause size={22} fill="currentColor" />{:else}<Play
        size={22}
        fill="currentColor"
      />{/if}
  </IconButton>
  {#if !compact && !ed.untimed}<IconButton
      label={t('editor.loop')}
      pressed={ed.looping}
      onclick={() => run('loop')}
    >
      <Repeat size={20} />
    </IconButton>{/if}
  <output class="num" aria-label={t('editor.position')}>{stamp(p.at)}</output>
  <label class="rate">
    <Gauge size={20} /><span class="sr">{t('common.rate')}</span><select
      value={p.rate}
      onchange={(e) => p.setRate(Number(e.currentTarget.value))}
    >
      {#each RATES as r (r)}<option value={r}>{r}×</option>{/each}
    </select>
  </label>
  {#if p.sources.length > 1}{#if compact || w < 760}<select
        class="src"
        aria-label={t('editor.source_label')}
        value={p.source}
        onchange={(e) => {
          const s = e.currentTarget.value as typeof p.source;
          p.setSource(s);
          if (!compact) void ed.wave(s);
        }}
      >
        {#each p.sources as s (s)}<option value={s}>{t(`editor.stem.${s}`)}</option>{/each}
      </select>{:else}<Segmented
        label={t('editor.source_label')}
        bind:value={source}
        options={p.sources.map((s) => ({ value: s, label: t(`editor.stem.${s}`) }))}
        onchange={(s) => {
          p.setSource(s);
          void ed.wave(s);
        }}
      />{/if}{/if}
  {#if !compact}
    {#if !ed.simple}<IconButton
        label={t(ed.humming ? 'editor.hum_stop' : 'editor.hum')}
        pressed={ed.humming}
        disabled={!ed.doc.notes.length}
        onclick={() => run('play_notes')}
      >
        {#if ed.humming}<Square size={18} fill="currentColor" />{:else}<KeyboardMusic
            size={20}
          />{/if}
      </IconButton><IconButton
        label={t('editor.guide')}
        pressed={ed.guide}
        onclick={() => (ed.guide = !ed.guide)}
      >
        <AudioLines size={20} />
      </IconButton>{/if}
    {#if !ed.untimed}<span class="off">
        <span>{t('editor.offset.label')}</span><Stepper
          label={t('editor.offset.label')}
          min={-30000}
          max={30000}
          step={10}
          value={offset}
          format={(v) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v)} ms`}
          onchange={(v) => ed.run(t('editor.op.offset'), L.setOffset(ed.doc, v), 'offset')}
        />
      </span>{/if}
  {/if}
  {#if p.failed || !p.sources.length}<p class="bad" role="alert">{t('editor.no_audio')}</p>{/if}
</div>

<style>
  .t {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 10px;
    min-height: 60px;
  }
  .t > :global(*) {
    flex: none;
  }
  output {
    min-width: 86px;
    font-size: var(--t-lg);
    font-weight: 700;
  }
  .rate {
    display: flex;
    align-items: center;
    gap: 2px;
    color: var(--ink-2);
  }
  select {
    appearance: none;
    height: var(--ctl);
    padding: 0 12px 0 8px;
    border: 0;
    border-radius: 99px;
    background: none;
    font-weight: 700;
    cursor: pointer;
  }
  select:hover {
    background: var(--fill);
  }
  .off {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-left: auto;
    font-weight: 700;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .off :global(output) {
    min-width: 76px;
    font-size: var(--t);
  }
  .bad {
    color: var(--bad);
    font-size: var(--t-sm);
  }
  .compact {
    justify-content: space-between;
  }
  @media (max-width: 1180px) {
    .off > span {
      display: none;
    }
  }
</style>
