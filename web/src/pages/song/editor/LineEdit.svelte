<script lang="ts">
  import { ArrowDownToLine, Play, Trash2 } from '@lucide/svelte';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import * as L from './lyrics';
  import { doubtful, lineText, type ELine } from './model';
  import type { Editor } from './store.svelte';

  /** The selected line: edit its text, translation and part directly. */
  let {
    ed,
    line,
    input = $bindable(),
    onnext,
  }: { ed: Editor; line: ELine; input?: HTMLInputElement; onnext: (d: number) => void } = $props();
  const lang = $derived(Object.keys(line.translations)[0] ?? 'zh-Hant'),
    text = $derived(lineText(line)),
    translation = $derived(line.translations[lang] ?? '');
  const parts = $derived(
    (['a', 'b', 'c', 'd', 'all'] as Part[])
      .filter((p) => !['c', 'd'].includes(p) || ed.doc.lines.some((l) => l.part === p))
      .map((p) => ({ value: p, label: t(`editor.part.${p}`) })),
  );
  function commit(el: HTMLInputElement) {
    const v = el.value;
    if (!v.trim()) {
      el.value = text;
      return;
    }
    if (v !== text) ed.run(t('editor.op.text'), L.setText(ed.doc, line.id, v));
    el.value = lineText(ed.current ?? line);
  }
  function keys(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    if (e.isComposing) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      e.currentTarget.blur();
      /* Fire change to write it, so switching lines later does not fire it again. */
      onnext(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.currentTarget.value = text;
      e.currentTarget.blur();
    }
  }
</script>

<div class="e">
  {#if !ed.untimed && doubtful(line) && !ed.pending.some((c) => c.line_id === line.id)}<div
      class="vague"
    >
      <p>{t('editor.vague.text')}</p>
      <Button onclick={() => ed.run(t('editor.op.confirm'), L.confirmLine(ed.doc, line.id))}>
        {t('editor.vague.ok')}
      </Button>
    </div>{/if}
  <input
    bind:this={input}
    class="text"
    value={text}
    aria-label={t('editor.line_text')}
    autocomplete="off"
    spellcheck="false"
    enterkeyhint="next"
    onchange={(e) => commit(e.currentTarget)}
    onkeydown={keys}
  />
  <input
    value={translation}
    placeholder={t('editor.translation')}
    aria-label={t('editor.translation')}
    autocomplete="off"
    onchange={(e) =>
      ed.run(
        t('editor.op.translation'),
        L.setTranslation(ed.doc, line.id, lang, e.currentTarget.value),
      )}
  />
  <div class="r">
    <Segmented
      label={t('editor.part.label')}
      value={line.part}
      options={parts}
      onchange={(p) => ed.run(t('editor.op.part'), L.setLine(ed.doc, [line.id], { part: p }))}
    />
    <button
      class={['bg', { on: line.background }]}
      aria-pressed={line.background}
      onclick={() =>
        ed.run(t('editor.op.part'), L.setLine(ed.doc, [line.id], { background: !line.background }))}
    >
      {t('editor.background')}
    </button>
    <button
      class={['bg', { on: line.spoken }]}
      aria-pressed={!!line.spoken}
      title={t('editor.spoken_hint')}
      onclick={() =>
        ed.run(t('editor.op.spoken'), L.setLine(ed.doc, [line.id], { spoken: !line.spoken }))}
    >
      {t('editor.spoken')}
    </button>
    <span class="act">
      {#if !ed.untimed}<IconButton label={t('editor.play_line')} onclick={() => ed.playLine(line)}>
          <Play size={20} />
        </IconButton>{/if}
      <IconButton
        label={t('editor.merge_next')}
        disabled={!L.nextInLane(ed.doc, line)}
        onclick={() => ed.run(t('editor.op.merge_line'), L.mergeLines(ed.doc, line.id))}
      >
        <ArrowDownToLine size={20} />
      </IconButton>
      <IconButton
        label={t('editor.delete_line')}
        onclick={() => {
          const i = ed.doc.lines.indexOf(line);
          ed.run(t('editor.op.delete_line'), L.deleteLines(ed.doc, [line.id]));
          ed.pickLine(ed.doc.lines[Math.min(i, ed.doc.lines.length - 1)]?.id ?? null);
        }}
      >
        <Trash2 size={20} />
      </IconButton>
    </span>
  </div>
</div>

<style>
  .e {
    display: grid;
    gap: 8px;
    padding: 4px 0 10px;
  }
  input {
    width: 100%;
    min-height: 44px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    caret-color: var(--accent);
  }
  input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  input::placeholder {
    color: var(--ink-3);
  }
  .text {
    font-size: var(--t-lg);
    font-weight: 700;
    min-height: 48px;
  }
  .vague {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--t-sm);
    line-height: 1.5;
  }
  .vague p {
    margin: 0;
  }
  .vague :global(button) {
    flex: none;
  }
  .r {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .r :global(label) {
    padding: 0 13px;
  }
  .bg {
    min-height: var(--ctl);
    padding: 0 14px;
    border-radius: 99px;
    font-weight: 700;
    color: var(--ink-3);
  }
  .bg:hover {
    color: var(--ink);
  }
  .bg.on {
    background: var(--fill-3);
    color: var(--ink);
  }
  .act {
    display: flex;
    margin-left: auto;
    margin-right: -10px;
  }
</style>
