<script lang="ts">
  import { Pause, Play } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import * as L from './lyrics';
  import type { Editor } from './store.svelte';

  /** Move the whole lyrics earlier or later, adjusting while listening. */
  let { ed }: { ed: Editor } = $props();
  const o = $derived(ed.doc.offset_ms),
    at = $derived(ed.player.at - o),
    lines = $derived(ed.doc.lines.filter((l) => !l.background)),
    i = $derived(
      Math.max(
        0,
        lines.findLastIndex((l) => l.start_ms <= at + 300),
      ),
    );
  const set = (ms: number) => ed.run(t('editor.op.offset'), L.setOffset(ed.doc, ms), 'offset');
</script>

<p class="dim">{t('editor.offset.hint')}</p>
<div class="sing" aria-hidden="true">
  {#each [lines[i], lines[i + 1]] as l, k (l?.id ?? k)}{#if l}<p class={{ next: k }}>
        {#each l.tokens as x (x.id)}<span class={{ on: x.start_ms <= at }}>{x.text}</span>{/each}
      </p>{/if}{/each}
</div>
<Button wide onclick={() => ed.player.toggle()}>
  {#if ed.player.playing}<Pause size={20} fill="currentColor" />{t('common.pause')}{:else}<Play
      size={20}
      fill="currentColor"
    />{t('common.play')}{/if}
</Button>
<output class="num">
  {t(o > 0 ? 'editor.offset.later' : o < 0 ? 'editor.offset.earlier' : 'editor.offset.zero', {
    n: (Math.abs(o) / 1000).toFixed(2),
  })}
</output>
<div class="g" role="group" aria-label={t('editor.offset.label')}>
  <Button onclick={() => set(o - 100)}>{t('editor.offset.minus', { n: '0.1' })}</Button><Button
    onclick={() => set(o + 100)}
  >
    {t('editor.offset.plus', { n: '0.1' })}
  </Button>
  <Button onclick={() => set(o - 20)}>{t('editor.offset.minus', { n: '0.02' })}</Button><Button
    onclick={() => set(o + 20)}
  >
    {t('editor.offset.plus', { n: '0.02' })}
  </Button>
</div>
{#if o}<Button variant="ghost" onclick={() => set(0)}>{t('editor.offset.reset')}</Button>{/if}

<style>
  .sing {
    min-height: 128px;
    margin: 20px 0;
    display: grid;
    align-content: center;
    gap: 8px;
  }
  .sing p {
    font-size: 26px;
    font-weight: 900;
    line-height: 1.35;
  }
  .sing .next {
    font-size: 18px;
    font-weight: 700;
    opacity: 0.6;
  }
  span {
    opacity: 0.45;
  }
  .on {
    opacity: 1;
  }
  output {
    display: block;
    margin: 26px 0 12px;
    font-size: var(--t-lg);
    font-weight: 700;
    text-align: center;
  }
  .g {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin-bottom: 10px;
  }
</style>
