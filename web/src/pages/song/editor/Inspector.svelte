<script lang="ts">
  import { t } from '@/lib/i18n';
  import type { Part } from '@/lib/api/types';
  import Button from '@/lib/ui/Button.svelte';
  import { noteName } from '@/lib/ui/format';
  import type { Do } from './actions';
  import * as L from './lyrics';
  import * as N from './notes';
  import type { Editor } from './store.svelte';
  import { stamp } from './time';

  /** Below the timeline: what can be done with the selected words, notes or lines. */
  let { ed, run, caret = $bindable(0) }: { ed: Editor; run: Do; caret?: number } = $props();
  const line = $derived(ed.current),
    tok = $derived(ed.token),
    notes = $derived(ed.notes.size ? ed.doc.notes.filter((n) => ed.notes.has(n.id)) : []),
    one = $derived(notes.length === 1 ? notes[0] : null),
    o = $derived(ed.doc.offset_ms);
  const multi = $derived(tok ? [...tok.text.trim()].length > 1 : false),
    first = $derived(!!line && !!tok && line.tokens[0] === tok);
  const word = $derived(
    one?.tok != null
      ? ed.doc.lines
          .find((l) => l.id === one.line)
          ?.tokens.find((x) => x.id === one.tok)
          ?.text.trim()
      : null,
  );
  function patch(p: L.TokenPatch) {
    if (line && tok)
      ed.run(
        t(p.text !== undefined ? 'editor.op.text' : 'editor.op.reading'),
        L.setToken(ed.doc, line.id, tok.id, p),
      );
  }
  const parts: Part[] = ['a', 'b', 'all'];
  const onkeydown = (e: KeyboardEvent & { currentTarget: HTMLInputElement }) => {
    if (e.isComposing) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      e.currentTarget.blur();
      run(e.shiftKey ? 'prev' : 'next');
    } else if (e.key === 'Escape') e.currentTarget.blur();
  };
</script>

<div class="i">
  {#if notes.length}
    <p class="num">
      <b>{one ? noteName(one.midi) : t('editor.n_notes', { n: notes.length })}</b><small>
        {one ? `${stamp(one.start_ms + o)}　${one.end_ms - one.start_ms} ms` : ''}{one
          ? `　${word ? t('editor.on_word', { word }) : t('editor.no_word')}`
          : ''}
      </small>
    </p>
    <Button onclick={() => run('play_notes')}>
      {t(ed.humming ? 'editor.hum_end' : 'editor.hum_these')}
    </Button><Button onclick={() => run('snap_f0')} disabled={!ed.f0}>
      {t('editor.snap_f0')}
    </Button><Button onclick={() => run('octave')}>{t('editor.fix_octave')}</Button><Button
      onclick={() => run('assign')}
    >
      {t('editor.assign')}
    </Button>
    <Button variant="ghost" onclick={() => run('split')}>{t('editor.split')}</Button><Button
      variant="ghost"
      disabled={notes.length < 2}
      onclick={() => run('merge')}
    >
      {t('editor.merge')}
    </Button>
    <select
      aria-label={t('editor.part.label')}
      value={new Set(notes.map((n) => n.part)).size === 1 ? notes[0].part : ''}
      onchange={(e) =>
        ed.run(t('editor.op.part'), N.setPart(ed.doc, ed.notes, e.currentTarget.value as Part))}
    >
      <option value="" disabled>{t('editor.part.label')}</option>{#each parts as p (p)}<option
          value={p}
        >
          {t('editor.part.label')}
          {t(`editor.part.${p}`)}
        </option>{/each}
    </select>
    <Button variant="ghost" onclick={() => run('delete')}>{t('common.delete')}</Button>
  {:else if tok && line}
    {#key tok.id}
      <label>
        {t('editor.word')}<input
          id="tok-text"
          class="w"
          value={tok.text}
          autocomplete="off"
          spellcheck="false"
          onselect={(e) =>
            (caret = [...e.currentTarget.value.slice(0, e.currentTarget.selectionStart ?? 0)]
              .length)}
          onkeyup={(e) =>
            (caret = [...e.currentTarget.value.slice(0, e.currentTarget.selectionStart ?? 0)]
              .length)}
          onclick={(e) =>
            (caret = [...e.currentTarget.value.slice(0, e.currentTarget.selectionStart ?? 0)]
              .length)}
          onchange={(e) => {
            if (e.currentTarget.value.trim()) patch({ text: e.currentTarget.value });
            else e.currentTarget.value = tok.text;
          }}
          {onkeydown}
        />
      </label>
      <label>
        {t('editor.ruby')}<input
          value={tok.ruby ?? ''}
          autocomplete="off"
          spellcheck="false"
          onchange={(e) => patch({ ruby: e.currentTarget.value })}
          {onkeydown}
        />
      </label>
      <label>
        {t('editor.roman')}<input
          value={tok.roman ?? ''}
          autocomplete="off"
          spellcheck="false"
          onchange={(e) => patch({ roman: e.currentTarget.value })}
          {onkeydown}
        />
      </label>
    {/key}
    <p class="num"><small>{stamp(tok.start_ms + o)}<br />{tok.end_ms - tok.start_ms} ms</small></p>
    <Button variant="ghost" disabled={!multi} onclick={() => run('split')}>
      {t('editor.split')}
    </Button><Button
      variant="ghost"
      disabled={line.tokens.at(-1) === tok}
      onclick={() => run('merge')}
    >
      {t('editor.merge')}
    </Button><Button variant="ghost" disabled={first} onclick={() => run('split_line')}>
      {t('editor.split_line')}
    </Button><Button variant="ghost" onclick={() => run('delete')}>{t('common.delete')}</Button>
  {:else if ed.toks.size && line}
    <p><b>{t('editor.n_words', { n: ed.toks.size })}</b></p>
    <Button onclick={() => run('merge')}>{t('editor.merge')}</Button><Button
      variant="ghost"
      onclick={() => run('delete')}
    >
      {t('common.delete')}
    </Button>
  {:else if ed.odd.length && !line}
    <p>{t('editor.odd', { n: ed.odd.length })}</p>
    <Button
      onclick={() => {
        ed.pickNotes(ed.odd.slice(0, 1));
        ed.reveal();
      }}
    >
      {t('editor.odd_show')}
    </Button><Button
      variant="ghost"
      onclick={() => {
        ed.run(t('editor.op.octave'), N.fixOctave(ed.doc, ed.odd, ed.f0));
      }}
    >
      {t('editor.odd_fix')}
    </Button>
  {:else if line}
    <p class="num t">
      <b class="cut">{line.tokens.map((x) => x.text).join('')}</b><small>
        {stamp(line.start_ms + o)}–{stamp(line.end_ms + o)}
      </small>
    </p>
    <Button onclick={() => run('tap')}>{t('editor.tap.start')}</Button>{#if !ed.simple}<Button
        variant="ghost"
        onclick={() => ed.run(t('editor.op.time'), L.alignToNotes(ed.doc, line.id))}
      >
        {t('editor.align_notes')}
      </Button>{/if}<Button
      variant="ghost"
      onclick={() => ed.run(t('editor.op.time'), L.spread(ed.doc, line.id))}
    >
      {t('editor.spread')}
    </Button>
    {#if ed.odd.length}<Button
        variant="ghost"
        onclick={() => {
          ed.pickNotes(ed.odd);
          ed.reveal();
        }}
      >
        {t('editor.odd', { n: ed.odd.length })}
      </Button>{/if}
  {:else}<p class="dim">{t(ed.simple ? 'editor.pick_hint_simple' : 'editor.pick_hint')}</p>{/if}
</div>

<style>
  .i {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 60px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  p {
    flex: none;
    margin-right: 10px;
    min-width: 110px;
  }
  .t {
    max-width: 320px;
  }
  b,
  small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    font-weight: 500;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 700;
    font-size: var(--t-sm);
    white-space: nowrap;
    margin-right: 8px;
  }
  input {
    width: 104px;
    height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    font-weight: 500;
    font-size: var(--t);
  }
  .w {
    width: 118px;
    font-weight: 700;
  }
  input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  select {
    appearance: none;
    height: var(--ctl);
    padding: 0 16px;
    border: 0;
    border-radius: 99px;
    background: none;
    font-weight: 700;
    color: var(--ink-2);
    cursor: pointer;
    flex: none;
  }
  select:hover {
    background: var(--fill);
    color: var(--ink);
  }
  .i :global(.b) {
    flex: none;
    padding-inline: 16px;
  }
</style>
