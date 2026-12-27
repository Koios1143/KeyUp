<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { glide } from '@/lib/ui/motion';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import LineEdit from './LineEdit.svelte';
  import * as L from './lyrics';
  import { doubtful, lineText } from './model';
  import type { Editor } from './store.svelte';

  let {
    ed,
    input = $bindable(),
    onwrong,
  }: {
    ed: Editor;
    input?: HTMLInputElement;
    /** The whole lyrics are wrong */
    onwrong: () => void;
  } = $props();
  let list = $state<HTMLOListElement>(),
    adding = $state<number | null>(null),
    draft = $state('');
  const o = $derived(ed.doc.offset_ms),
    at = $derived(ed.player.at - o),
    playing = $derived(ed.player.playing),
    conflicts = $derived(new Set(ed.pending.map((c) => c.line_id)));
  $effect(() => {
    const id = ed.line;
    if (id)
      requestAnimationFrame(() =>
        list?.querySelector(`[data-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' }),
      );
  });
  // During playback, scroll along to the line being sung (without changing the selection).
  const live = $derived(
    playing && !ed.untimed
      ? (ed.doc.lines.find((l) => !l.background && l.start_ms <= at && at < l.end_ms)?.id ?? null)
      : null,
  );
  $effect(() => {
    if (live && ed.follow && !ed.tap)
      list
        ?.querySelector(`[data-id="${CSS.escape(live)}"]`)
        ?.scrollIntoView({ block: 'nearest', behavior: glide() });
  });
  function step(d: number) {
    const i = ed.doc.lines.findIndex((l) => l.id === ed.line) + d,
      l = ed.doc.lines[i];
    if (l) {
      ed.pickLine(l.id);
      requestAnimationFrame(() => {
        input?.focus();
        input?.select();
      });
    }
  }
  /** Start typing a new line at the given time. */
  export function add(ms: number) {
    adding = ms;
    draft = '';
    requestAnimationFrame(() => document.getElementById('new-line')?.focus());
  }
  let short = $state(false);
  function create() {
    if (adding === null) return;
    if (!draft.trim()) {
      adding = null;
      return;
    }
    const part = ed.current?.part ?? 'a',
      r = ed.untimed
        ? L.insertLine(ed.doc, ed.line, draft, part)
        : L.addLine(ed.doc, adding, draft, part);
    short = !r;
    if (!r) return;
    ed.run(t('editor.op.add_line'), r.doc);
    ed.pickLine(r.id);
    adding = null;
  }
  const pick = (id: string) => {
    ed.pickLine(id);
    const l = ed.current;
    if (l && !ed.untimed && !ed.player.playing) ed.player.seek(Math.max(0, l.start_ms + o));
  };
</script>

<div class="wrong">
  <span class="dim">{t('editor.wrong.lead')}</span><Button
    variant="ghost"
    disabled={!!ed.tap}
    onclick={onwrong}
  >
    {t('editor.wrong.title')}
  </Button>
</div>
{#if !ed.doc.lines.length}<p class="none dim">{t('editor.no_lines')}</p>{/if}
<ol bind:this={list}>
  {#each ed.doc.lines as l (l.id)}{const on = $derived(l.id === ed.line)}
    <li data-id={l.id} class={{ on, live: l.id === live }}>
      <button
        class={['row', { plain: ed.untimed }]}
        aria-expanded={on}
        onclick={() => (on && !ed.untimed ? ed.playLine(l) : pick(l.id))}
      >
        {#if !ed.untimed}<span class="num time">{clock(l.start_ms + o)}</span>{/if}
        <span
          class={['txt', { back: l.background }]}
          style:color={l.part === 'a' ? undefined : `var(--${l.part})`}
        >
          {#if on || l.id === live}{#each l.tokens as k (k.id)}<span
                class={{ sung: playing && k.start_ms <= at, sel: ed.toks.has(k.id) }}
              >
                {#if k.ruby}<ruby>{k.text}<rt>{k.ruby}</rt></ruby>{:else}{k.text}{/if}
              </span>{/each}{:else}{lineText(l)}{/if}
        </span>
        <span class="tag">
          {#if conflicts.has(l.id)}<em>
              {t('editor.tag.conflict')}
            </em>{:else if !ed.untimed && doubtful(l)}<em>{t('editor.tag.check')}</em>{/if}{[
            l.part !== 'a' ? t(`editor.part.${l.part}`) : '',
            l.background ? t('editor.background') : '',
            l.spoken ? t('editor.spoken') : '',
          ]
            .filter(Boolean)
            .join(t('common.sep.comma'))}
        </span>
      </button>
      {#if on}<LineEdit {ed} line={l} bind:input onnext={step} />{/if}
    </li>
  {/each}
</ol>
<div class="add">
  {#if adding === null}<Button
      variant="ghost"
      onclick={() => add(Math.max(0, ed.player.now() - o))}
    >
      <Plus size={20} />{t('editor.add_line')}
    </Button>
  {:else}<form
      onsubmit={(e) => {
        e.preventDefault();
        create();
      }}
    >
      <label for="new-line">
        {ed.untimed
          ? t(ed.current ? 'editor.add_line_after' : 'editor.add_line_last')
          : t('editor.add_line_at', { time: clock(adding + o) })}
      </label><input
        id="new-line"
        bind:value={draft}
        autocomplete="off"
        aria-invalid={short}
        onkeydown={(e) => {
          if (e.key === 'Escape') adding = null;
        }}
      />{#if short}<small role="alert">{t('editor.no_room')}</small>{/if}
      <div>
        <Button variant="primary" type="submit">{t('editor.add')}</Button><Button
          variant="ghost"
          onclick={() => (adding = null)}
        >
          {t('common.cancel')}
        </Button>
      </div>
    </form>{/if}
</div>

<style>
  .wrong {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-right: -12px;
    font-size: var(--t-sm);
  }
  li {
    border-top: 1px solid var(--line);
    content-visibility: auto;
    contain-intrinsic-size: auto 48px;
    scroll-margin: 60px 0;
  }
  li:first-child {
    border-top: 0;
  }
  .on {
    content-visibility: visible;
  }
  .row {
    display: grid;
    grid-template-columns: 46px minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 48px;
    padding: 7px 0;
    text-align: left;
  }
  .plain {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .time {
    color: var(--ink-3);
    font-size: var(--t-xs);
  }
  .txt {
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .back {
    opacity: 0.72;
  }
  .on .txt {
    font-weight: 700;
  }
  .live .time {
    color: var(--ink);
    font-weight: 700;
  }
  .row:hover .txt {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  .txt span {
    transition: opacity 0.1s;
  }
  .live .txt span:not(.sung) {
    opacity: 0.5;
  }
  .on .txt .sel {
    background: var(--accent);
    color: var(--on-accent);
    border-radius: 4px;
  }
  rt {
    font-size: 12px;
    font-weight: 500;
  }
  .tag {
    font-size: var(--t-xs);
    color: var(--ink-3);
    white-space: nowrap;
  }
  em {
    font-style: normal;
    color: var(--warn);
    margin-right: 6px;
  }
  .none {
    padding: 24px 0;
  }
  .add {
    padding: 12px 0 28px;
    margin-left: -12px;
  }
  form {
    display: grid;
    gap: 8px;
    padding-left: 12px;
  }
  label {
    font-weight: 700;
  }
  input {
    min-height: 48px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  small {
    color: var(--bad);
  }
  form div {
    display: flex;
    gap: 8px;
  }
</style>
