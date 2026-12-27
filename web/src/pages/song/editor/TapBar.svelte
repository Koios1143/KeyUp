<script lang="ts">
  import { Undo2 } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import { RATES } from './player.svelte';
  import type { Editor } from './store.svelte';

  /** Tap timing: press once at each word as it is sung. */
  let { ed }: { ed: Editor } = $props();
  const s = $derived(ed.tap),
    n = $derived(ed.tapCount),
    here = $derived(s ? s.items.slice(Math.max(0, n - 1), n + 11) : []);
</script>

{#if s}
  <div class="bar" role="group" aria-label={t('editor.tap.start')}>
    <p class="words" aria-live="off">
      {#each here as x, i (x.tok)}<span
          class={{
            done: n > 0 && i === 0,
            next: i === (n > 0 ? 1 : 0),
            brk: i > 0 && here[i - 1].line !== x.line,
          }}
        >
          {x.text}
        </span>{/each}
    </p>
    <button
      class="hit"
      onpointerdown={(e) => {
        e.preventDefault();
        ed.tapDown();
      }}
      onpointerup={() => ed.tapUp()}
    >
      {t('editor.tap.hit')}<kbd>Space</kbd>
    </button>
    <div class="r">
      <span class="dim">{t('editor.tap.hint')}</span><span class="num dim">
        {n} / {s.items.length}
      </span>
      <Button variant="ghost" disabled={!n} onclick={() => ed.tapBack()}>
        <Undo2 size={20} />{t('editor.tap.back')}
      </Button>
      <select
        aria-label={t('common.rate')}
        value={ed.player.rate}
        onchange={(e) => ed.player.setRate(Number(e.currentTarget.value))}
      >
        {#each RATES as r (r)}<option value={r}>{r}×</option>{/each}
      </select>
      <span class="lat">
        <span>{t('editor.tap.latency')}</span><Stepper
          label={t('editor.tap.latency')}
          min={-200}
          max={300}
          step={10}
          value={ed.tapLatency}
          format={(v) => `${v} ms`}
          onchange={(v) => ed.setLatency(v)}
        />
      </span>
      <Button variant="ghost" onclick={() => ed.endTap(false)}>{t('common.cancel')}</Button><Button
        variant="primary"
        disabled={!n}
        onclick={() => ed.endTap(true)}
      >
        {t('editor.tap.finish')}
      </Button>
    </div>
  </div>
{/if}

<style>
  .bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 8px 20px;
    align-items: center;
    padding: 10px 0;
  }
  .words {
    white-space: nowrap;
    overflow: hidden;
    font-size: calc(30px * var(--scale));
    font-weight: 900;
    line-height: 1.4;
    -webkit-mask: linear-gradient(90deg, #000 75%, transparent);
    mask: linear-gradient(90deg, #000 75%, transparent);
  }
  .words span {
    opacity: 0.4;
  }
  .words .done {
    opacity: 0.75;
  }
  .words .next {
    opacity: 1;
    text-decoration: underline;
    text-underline-offset: 8px;
    text-decoration-thickness: 3px;
  }
  .brk {
    margin-left: 0.8em;
  }
  .hit {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 60px;
    padding: 0 34px;
    border-radius: 99px;
    background: var(--fill-3);
    font-weight: 900;
    font-size: var(--t-lg);
    touch-action: none;
  }
  .hit:active {
    background: var(--accent);
    color: var(--on-accent);
  }
  kbd {
    font: inherit;
    font-size: var(--t-xs);
    padding: 0 8px;
    border: 1px solid currentColor;
    border-radius: 6px;
    opacity: 0.7;
  }
  .r {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }
  .r > .dim:first-child {
    margin-right: auto;
  }
  .lat {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--t-sm);
  }
  select {
    appearance: none;
    height: var(--ctl);
    padding: 0 14px;
    border: 0;
    border-radius: 99px;
    background: var(--fill);
    font-weight: 700;
  }
</style>
