<script lang="ts">
  import { onMount } from 'svelte';
  import { ChevronLeft, ChevronRight, Play } from '@lucide/svelte';
  import type { LyricConflict } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import * as L from './lyrics';
  import { lineText } from './model';
  import type { Editor } from './store.svelte';
  import { diffText, type Piece } from './tokenize';

  /** Compare the fetched lyrics with what the model heard, one by one. */
  let { ed }: { ed: Editor } = $props();
  let id = $state<string | null>(null);
  const all = $derived(ed.doc.conflicts),
    left = $derived(ed.pending),
    cur = $derived(all.find((c) => c.id === id) ?? left[0] ?? all[0]),
    index = $derived(cur ? all.indexOf(cur) : -1);
  const line = $derived(cur && ed.doc.lines.find((l) => l.id === cur.line_id)),
    pieces = $derived(
      cur ? diffText(cur.source_text, cur.heard_text) : ([[], []] as [Piece[], Piece[]]),
    );
  const origin = $derived(ed.song?.quality.origin ?? 'none');
  onMount(() => {
    if (cur) open(cur);
  });
  const go = (d: number) => {
    const c = all[index + d];
    if (c) open(c);
  };
  function open(c: LyricConflict) {
    id = c.id;
    ed.pickLine(ed.doc.lines.some((l) => l.id === c.line_id) ? c.line_id : null, false);
    ed.reveal(c.start_ms + ed.doc.offset_ms);
  }
  function choose(heard: boolean) {
    if (!cur) return;
    const next = all.slice(index + 1).find((c) => !c.resolved) ?? left.find((c) => c.id !== cur.id);
    ed.run(t('editor.op.conflict'), L.resolveConflict(ed.doc, cur.id, heard, origin));
    if (next) open(next);
  }
  const every = (heard: boolean) =>
    ed.run(t('editor.op.conflict_all'), L.resolveAll(ed.doc, heard, origin));
  const play = () =>
    cur && ed.playRange(cur.start_ms + ed.doc.offset_ms - 400, cur.end_ms + ed.doc.offset_ms + 400);
</script>

{#snippet text(list: Piece[])}{#if list.length}{#each list as p, i (i)}<span
        class={{ diff: !p.same }}
      >
        {p.text}
      </span>{/each}{:else}<span class="dim">{t('editor.conflict.empty')}</span>{/if}{/snippet}

{#if !cur}<p class="dim none">{t('editor.conflict.none')}</p>
{:else}
  <div class="top">
    <p class="num">
      <b>
        {left.length ? t('editor.conflict.left', { n: left.length }) : t('editor.conflict.done')}
      </b>
    </p>
    <span>
      <IconButton label={t('editor.conflict.prev')} disabled={index <= 0} onclick={() => go(-1)}>
        <ChevronLeft />
      </IconButton><span class="num dim">{index + 1} / {all.length}</span><IconButton
        label={t('editor.conflict.next')}
        disabled={index >= all.length - 1}
        onclick={() => go(1)}
      >
        <ChevronRight />
      </IconButton>
    </span>
  </div>
  <div class="ctx">
    <IconButton label={t('editor.conflict.play')} solid onclick={play}>
      <Play size={20} fill="currentColor" />
    </IconButton>
    <p>
      <span class="num dim">{clock(cur.start_ms + ed.doc.offset_ms)}</span>
      {line ? lineText(line) : t('editor.conflict.gone')}
    </p>
  </div>
  <div class="two" role="group" aria-label={t('editor.conflict.choose')}>
    <button
      class={{ on: cur.resolved && !cur.use_heard }}
      aria-pressed={cur.resolved && !cur.use_heard}
      onclick={() => choose(false)}
    >
      <small>{t('editor.conflict.source')}</small><b>{@render text(pieces[0])}</b>
    </button>
    <button
      class={{ on: cur.resolved && cur.use_heard }}
      aria-pressed={cur.resolved && cur.use_heard}
      onclick={() => choose(true)}
    >
      <small>
        {t('editor.conflict.heard')}　{t(
          cur.confidence >= 0.8
            ? 'editor.conflict.sure'
            : cur.confidence >= 0.5
              ? 'editor.conflict.maybe'
              : 'editor.conflict.unsure',
        )}
      </small><b>{@render text(pieces[1])}</b>
    </button>
  </div>
  {#if left.length > 1}<div class="all">
      <Button onclick={() => every(false)}>
        {t('editor.conflict.all_source', { n: left.length })}
      </Button><Button variant="ghost" onclick={() => every(true)}>
        {t('editor.conflict.all_heard')}
      </Button>
    </div>{/if}
  <ol>
    {#each all as c, i (c.id)}<li>
        <button aria-current={c === cur} onclick={() => open(c)}>
          <span class="num dim">{clock(c.start_ms + ed.doc.offset_ms)}</span><span class="cut">
            {c.source_text || '—'} / {c.heard_text || '—'}
          </span><small class={{ dim: c.resolved }}>
            {c.resolved
              ? t(c.use_heard ? 'editor.conflict.used_heard' : 'editor.conflict.used_source')
              : t('editor.conflict.todo')}
          </small><span class="sr">{i + 1}</span>
        </button>
      </li>{/each}
  </ol>
{/if}

<style>
  .none {
    padding: 24px 0;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .top > span {
    display: flex;
    align-items: center;
    margin-right: -10px;
  }
  .ctx {
    display: flex;
    align-items: center;
    gap: 14px;
    margin: 10px 0 18px;
  }
  .ctx p {
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .two {
    display: grid;
  }
  .two button {
    text-align: left;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .two button:last-child {
    border-bottom: 1px solid var(--line);
  }
  .two small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .two b {
    display: block;
    margin-top: 4px;
    font-size: calc(24px * var(--scale));
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .two button:hover b {
    text-decoration: underline;
    text-underline-offset: 6px;
    text-decoration-thickness: 2px;
  }
  .diff {
    color: var(--warn);
  }
  .on small::after {
    content: ' ✓';
  }
  .on small {
    color: var(--ink);
    font-weight: 700;
  }
  .all {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 18px;
  }
  ol {
    margin-top: 26px;
  }
  li button {
    display: grid;
    grid-template-columns: 46px minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 44px;
    text-align: left;
  }
  li small {
    font-size: var(--t-xs);
    color: var(--warn);
  }
  li small.dim {
    color: var(--ink-3);
  }
  li [aria-current='true'] {
    font-weight: 700;
  }
  li button:hover {
    background: var(--fill);
  }
</style>
