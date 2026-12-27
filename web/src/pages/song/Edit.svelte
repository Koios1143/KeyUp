<script lang="ts">
  import {
    ArrowLeft,
    CircleQuestionMark,
    Magnet,
    MousePointer2,
    Music,
    Pencil,
    Redo2,
    RulerDimensionLine,
    Undo2,
    ZoomIn,
    ZoomOut,
  } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { go } from '@/app/router.svelte';
  import { lang, t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { perform, type Do } from './editor/actions';
  import Conflicts from './editor/Conflicts.svelte';
  import Inspector from './editor/Inspector.svelte';
  import { action } from './editor/keys';
  import Lines from './editor/Lines.svelte';
  import Minimap from './editor/Minimap.svelte';
  import Offset from './editor/Offset.svelte';
  import Shortcuts from './editor/Shortcuts.svelte';
  import { Editor, type Panel } from './editor/store.svelte';
  import TapBar from './editor/TapBar.svelte';
  import type { SnapMode } from './editor/time';
  import Timeline from './editor/Timeline.svelte';
  import Transport from './editor/Transport.svelte';

  let { params }: { params: Record<string, string> } = $props();
  const allowed = $derived(!!session.me && !session.isGuest),
    small = () => innerWidth < 760 || innerHeight < 420;
  let ed = $state.raw<Editor | null>(null),
    phone = $state(small()),
    help = $state(false),
    leaving = $state(false),
    caret = $state(0),
    input = $state<HTMLInputElement>(),
    lines = $state<Lines>(),
    timeline = $state<Timeline>();
  const SNAPS: SnapMode[] = ['off', 'edge', '1', '2', '4', '8'];

  $effect(() => {
    const id = params.id;
    if (!allowed) return;
    const e = new Editor(id);
    ed = e;
    void e.load();
    return () => {
      e.dispose();
      ed = null;
    };
  });
  onMount(() => {
    const f = () => (phone = small());
    addEventListener('resize', f);
    return () => removeEventListener('resize', f);
  });
  $effect(() => {
    if (phone && ed?.panel === 'lyrics' && ed.tap) ed.endTap(false);
    if (ed?.panel === 'offset' && (!phone || ed.untimed)) ed.panel = 'lyrics';
  });
  /** Simple mode has no notes, so these actions do not apply. */
  const NOTE_ONLY = ['draw_tool', 'play_notes', 'snap_f0', 'octave', 'assign'];
  // Sound guide tones from the pitch guide during playback.
  $effect(() => {
    const e = ed;
    if (!e || !e.guide || !e.player.playing) return;
    e.synth.start(
      () => ({ list: e.doc.notes, offset: e.doc.offset_ms }),
      () => e.player.now(),
      () => e.player.rate,
    );
    return () => e.synth.stop();
  });
  const back = $derived(`/songs/${params.id}`);
  const run: Do = (a, o) => !!ed && perform(ed, a, { caret, ...o });
  /** When the whole lyrics are wrong, leave the editor and go to "Wrong lyrics". */
  const wrong = $derived(`${back}/lyrics`);
  let dest = $state<string | null>(null);
  function leave(to = back) {
    dest = to;
    if (ed?.dirty) leaving = true;
    else go(to);
  }
  async function saveAndLeave() {
    if (await ed?.save()) go(dest ?? back);
    else leaving = false;
  }
  function edit() {
    if (!ed) return;
    ed.panel = 'lyrics';
    requestAnimationFrame(() => {
      const el = ed?.token ? document.getElementById('tok-text') : input;
      if (el instanceof HTMLInputElement) {
        el.focus();
        el.select();
      }
    });
  }
  function addLine(ms: number) {
    if (ed) ed.panel = 'lyrics';
    requestAnimationFrame(() => lines?.add(ms));
  }

  function onkeydown(e: KeyboardEvent) {
    if (!ed || ed.phase !== 'ready' || document.querySelector('dialog[open]')) return;
    if (ed.tap) {
      if (e.code === 'Space') {
        e.preventDefault();
        if (!e.repeat) ed.tapDown();
      } else if (e.code === 'Backspace') {
        e.preventDefault();
        ed.tapBack();
      } else if (e.code === 'Enter' && !(e.target as HTMLElement).closest('button')) {
        e.preventDefault();
        ed.endTap(true);
      } else if (e.code === 'Escape') {
        e.preventDefault();
        ed.endTap(false);
      }
      return;
    }
    const a = action(e),
      el = e.target as HTMLElement,
      field =
        /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) && (el as HTMLInputElement).type !== 'radio';
    if (!a) return;
    if (a === 'save') {
      e.preventDefault();
      if (field) el.blur();
      run('save');
      return;
    }
    if (field || e.isComposing) return;
    if (
      (a === 'edit' || a === 'play') &&
      el.closest('button, a, summary') &&
      !el.closest('[data-key-through]')
    )
      return;
    if (/^Arrow/.test(e.code) && el.closest('[role=radiogroup], [role=slider]')) return;
    if (phone && !['play', 'undo', 'redo', 'up', 'down', 'escape'].includes(a)) return;
    if (ed.simple && NOTE_ONLY.includes(a)) return;
    if (
      ed.untimed &&
      ![
        'play',
        'slower',
        'faster',
        'undo',
        'redo',
        'up',
        'down',
        'edit',
        'tap',
        'help',
        'escape',
      ].includes(a)
    )
      return;
    if (a === 'escape' && timeline?.cancelDrag()) {
      e.preventDefault();
      return;
    }
    if (a === 'help') {
      e.preventDefault();
      help = true;
      return;
    }
    if (a === 'edit') {
      e.preventDefault();
      edit();
      return;
    }
    if (run(a, { big: e.shiftKey, fine: e.altKey })) e.preventDefault();
  }
  const onkeyup = (e: KeyboardEvent) => {
    if (ed?.tap && e.code === 'Space') {
      e.preventDefault();
      ed.tapUp();
    }
  };
  const tabs = $derived<{ value: Panel; label: string }[]>([
    { value: 'lyrics', label: t('editor.tab.lyrics') },
    ...(ed?.simple
      ? []
      : [
          {
            value: 'conflicts' as Panel,
            label: ed?.pending.length
              ? t('editor.tab.conflicts_n', { n: ed.pending.length })
              : t('editor.tab.conflicts'),
          },
        ]),
    ...(phone && !ed?.untimed ? [{ value: 'offset' as Panel, label: t('editor.tab.offset') }] : []),
  ]);
  const status = $derived(
    !ed
      ? ''
      : ed.job && ed.job.state !== 'failed'
        ? t(ed.simple ? 'editor.source.percent_simple' : 'editor.source.percent', {
            n: Math.round(ed.job.progress * 100),
          })
        : ed.saving
          ? t('editor.saving')
          : ed.dirty
            ? t('editor.unsaved')
            : ed.savedAt
              ? t('editor.saved')
              : '',
  );
</script>

<svelte:window
  {onkeydown}
  {onkeyup}
  onbeforeunload={(e) => {
    if (ed?.dirty) {
      ed.keep();
      e.preventDefault();
    }
  }}
  onpagehide={() => ed?.keep()}
/>
<svelte:head>
  <title>{t('editor.title')}{ed?.song ? `${t('common.sep.colon')}${ed.song.title}` : ''}</title>
</svelte:head>

{#snippet panel(e: Editor)}
  {#if e.panel === 'lyrics'}<Lines
      ed={e}
      bind:this={lines}
      bind:input
      onwrong={() => leave(wrong)}
    />{:else if e.panel === 'conflicts'}<Conflicts ed={e} />{:else}<Offset ed={e} />{/if}
{/snippet}

{#if session.isPending}<Empty title={t('profile.pending.title')} hint={t('error.approval_pending')}>
    <Button href={back}>{t('common.back')}</Button>
  </Empty>
{:else if !allowed}<Empty title={t('editor.need_login')} hint={t('editor.need_login_hint')}>
    <Button variant="primary" href="/login">{t('common.sign_in')}</Button><Button href={back}>
      {t('common.back')}
    </Button>
  </Empty>
{:else if !ed || ed.phase === 'loading'}<div class="wait" role="status">{t('common.loading')}</div>
{:else if ed.phase === 'failed'}<Empty
    title={t('editor.load_failed')}
    hint={t(`error.${ed.error}`)}
  >
    <Button onclick={() => ed?.load()}>{t('common.retry')}</Button><Button
      variant="ghost"
      href={back}
    >
      {t('common.back')}
    </Button>
  </Empty>
{:else if ed.phase === 'missing'}
  <main class="missing">
    <header>
      <IconButton label={t('common.back')} onclick={() => go(back)}><ArrowLeft /></IconButton>
      <h1 class="cut">{ed.song?.title}</h1>
    </header>
    <h2>{t('editor.missing')}</h2>
    <p class="dim">{t(ed.simple ? 'editor.missing_simple' : 'editor.missing_hint')}</p>
    {#if ed.job}<p role="status">{status}</p>{:else}<Button variant="primary" href={wrong}>
        {t('editor.wrong.add')}
      </Button>{/if}
  </main>
{:else}
  <main class={{ phone }}>
    <header>
      <IconButton label={t('common.back')} onclick={() => leave()}><ArrowLeft /></IconButton>
      <div class="name">
        <h1 class="cut">{ed.song?.title}</h1>
        <p class="cut">
          {ed.song?.artist}{#if status}<span role="status">{status}</span>{/if}
        </p>
      </div>
      <span class="grp">
        <IconButton
          label={ed.undoLabel ? t('editor.undo', { what: ed.undoLabel }) : t('editor.undo_none')}
          disabled={!ed.undoLabel || !!ed.tap}
          onclick={() => ed?.undo()}
        >
          <Undo2 size={22} />
        </IconButton><IconButton
          label={ed.redoLabel ? t('editor.redo', { what: ed.redoLabel }) : t('editor.redo_none')}
          disabled={!ed.redoLabel || !!ed.tap}
          onclick={() => ed?.redo()}
        >
          <Redo2 size={22} />
        </IconButton>
      </span>
      {#if !phone && !ed.untimed}
        {#if !ed.simple}<span class="grp">
            <IconButton
              label={t('editor.tool.select')}
              pressed={ed.tool === 'select'}
              onclick={() => run('select_tool')}
            >
              <MousePointer2 size={20} />
            </IconButton><IconButton
              label={t('editor.tool.draw')}
              pressed={ed.tool === 'draw'}
              onclick={() => run('draw_tool')}
            >
              <Pencil size={20} />
            </IconButton>
          </span>{/if}
        <span class="grp">
          <label class="snap" title={t('editor.snap.label')}>
            <Magnet size={20} /><span class="sr">{t('editor.snap.label')}</span><select
              value={ed.snap}
              onchange={(e) => ed?.setSnap(e.currentTarget.value as SnapMode)}
            >
              {#each SNAPS as s (s)}<option
                  value={s}
                  disabled={Number(s) > 0 && ed.doc.beats_ms.length < 2}
                >
                  {t(ed.simple && s === 'edge' ? 'editor.snap.edge_simple' : `editor.snap.${s}`)}
                </option>{/each}
            </select>
          </label>
          <IconButton label={t('editor.ripple')} pressed={ed.ripple} onclick={() => run('ripple')}>
            <RulerDimensionLine size={20} />
          </IconButton>{#if !ed.simple}<IconButton
              label={t('editor.with_notes')}
              pressed={ed.withNotes}
              onclick={() => ed?.setWithNotes(!ed.withNotes)}
            >
              <Music size={20} />
            </IconButton>{/if}
        </span>
        <span class="grp">
          <IconButton label={t('editor.zoom_out')} onclick={() => run('zoom_out')}>
            <ZoomOut size={20} />
          </IconButton><IconButton label={t('editor.zoom_in')} onclick={() => run('zoom_in')}>
            <ZoomIn size={20} />
          </IconButton><IconButton label={t('editor.keys.title')} onclick={() => (help = true)}>
            <CircleQuestionMark size={20} />
          </IconButton>
        </span>
      {/if}
      <Button
        variant="primary"
        busy={ed.saving}
        disabled={!ed.dirty || !!ed.tap}
        onclick={() => run('save')}
      >
        {t('common.save')}
      </Button>
    </header>
    <aside aria-label={t('editor.panel')}>
      {#if tabs.length > 1}<div class="tabs">
          <Segmented label={t('editor.panel')} bind:value={ed.panel} options={tabs} />
        </div>{/if}
      <div class="scroll">{@render panel(ed)}</div>
    </aside>
    {#if !phone && ed.untimed}
      <section class="plain">
        <h2>{t('editor.untimed.title')}</h2>
        <p>{t('editor.untimed.text')}</p>
        <Button disabled={!!ed.tap || !ed.player.sources.length} onclick={() => run('tap')}>
          {t('editor.tap.start')}
        </Button>
      </section>
      <footer>
        {#if ed.tap}<TapBar {ed} />{:else}<Transport {ed} {run} />{/if}
      </footer>
    {:else if !phone}
      <section class="time">
        <div class="canvas">
          <Timeline {ed} bind:this={timeline} onedit={edit} onaddline={addLine} />
        </div>
        <Minimap {ed} />
      </section>
      <footer>
        {#if ed.tap}<TapBar {ed} />{:else}<Inspector {ed} {run} bind:caret /><Transport
            {ed}
            {run}
          />{/if}
      </footer>
    {:else}<footer><Transport {ed} {run} compact /></footer>{/if}
  </main>
  <Shortcuts bind:open={help} simple={ed.simple} />
  <Sheet bind:open={leaving} title={t('editor.leave.title')} center>
    <p>{t('editor.leave.text')}</p>
    {#snippet footer()}<Button
        variant="danger"
        onclick={() => {
          ed?.discard();
          go(dest ?? back);
        }}
      >
        {t('editor.leave.discard')}
      </Button><Button onclick={() => go(dest ?? back)}>{t('editor.leave.keep')}</Button><Button
        variant="primary"
        busy={ed?.saving}
        onclick={saveAndLeave}
      >
        {t('editor.leave.save')}
      </Button>{/snippet}
  </Sheet>
  <Sheet
    bind:open={
      () => !!ed?.stale,
      (v) => {
        if (!v && ed?.stale) ed.useStale(true);
      }
    }
    title={t('editor.stale.title')}
    center
  >
    <p>
      {t('editor.stale.text', {
        time: ed.stale
          ? new Date(ed.stale.at).toLocaleString(lang(), {
              dateStyle: 'medium',
              timeStyle: 'short',
            })
          : '',
      })}
    </p>
    {#snippet footer()}<Button variant="danger" onclick={() => ed?.useStale(false)}>
        {t('editor.stale.drop')}
      </Button><Button variant="primary" onclick={() => ed?.useStale(true)}>
        {t('editor.stale.use')}
      </Button>{/snippet}
  </Sheet>
{/if}
{#if ed}<Sheet
    bind:open={
      () => !!ed?.clash,
      (v) => {
        if (!v && ed) ed.clash = null;
      }
    }
    title={t('editor.clash.title')}
    center
  >
    <p>{t('editor.clash.text')}</p>
    <p class="num diff">
      {t('editor.clash.diff', { lines: ed.clash?.lines ?? 0, notes: ed.clash?.notes ?? 0 })}
    </p>
    {#snippet footer()}<Button
        variant="ghost"
        onclick={() => {
          if (ed) ed.clash = null;
        }}
      >
        {t('common.cancel')}
      </Button><Button onclick={() => ed?.takeTheirs()}>{t('editor.clash.theirs')}</Button><Button
        variant="primary"
        busy={ed?.saving}
        onclick={() => ed?.takeMine()}
      >
        {t('editor.clash.mine')}
      </Button>{/snippet}
  </Sheet>{/if}

<style>
  main {
    --side: clamp(330px, 25vw, 460px);
    height: 100dvh;
    display: grid;
    grid-template: calc(64px * var(--scale)) minmax(0, 1fr) auto / var(--side) minmax(0, 1fr);
    overflow: hidden;
  }
  header {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 20px 0 10px;
    border-bottom: 1px solid var(--line);
  }
  .name {
    flex: 1;
  }
  h1 {
    font-size: var(--t-lg);
    line-height: 1.25;
  }
  .name p {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .name p span {
    margin-left: 14px;
    color: var(--ink);
    font-weight: 700;
  }
  .grp {
    display: flex;
    align-items: center;
  }
  .grp + .grp {
    padding-left: 14px;
    border-left: 1px solid var(--line);
  }
  .snap {
    display: flex;
    align-items: center;
    color: var(--ink-2);
    padding-left: 6px;
  }
  select {
    appearance: none;
    height: var(--ctl);
    padding: 0 12px 0 8px;
    border: 0;
    border-radius: 99px;
    background: none;
    color: var(--ink);
    font-weight: 700;
    cursor: pointer;
  }
  select:hover {
    background: var(--fill);
  }
  aside {
    grid-row: 2 / 4;
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--line);
  }
  .tabs {
    padding: 12px 20px 8px;
  }
  .tabs :global(label) {
    padding: 0 14px;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 4px 20px 0;
    overscroll-behavior: contain;
  }
  .time {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    min-height: 0;
  }
  .canvas {
    min-height: 0;
  }
  footer {
    padding: 0 20px 4px;
    border-top: 1px solid var(--line);
  }
  .wait {
    display: grid;
    place-items: center;
    height: 100dvh;
    color: var(--ink-2);
  }
  .diff {
    margin-top: 10px;
    font-weight: 700;
  }
  .plain {
    display: grid;
    align-content: center;
    justify-items: start;
    gap: 14px;
    padding: 0 clamp(32px, 8vw, 160px);
  }
  .plain p {
    max-width: 34em;
    color: var(--ink-2);
    margin-bottom: 8px;
  }
  .missing {
    display: block;
    overflow: auto;
    padding: 0 var(--gut) 60px;
    max-width: 760px;
    margin: 0 auto;
  }
  .missing header {
    padding: 0;
    margin: 0 0 24px -10px;
    height: 64px;
  }
  .missing p {
    margin: 6px 0 28px;
  }
  .phone {
    grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr);
  }
  .phone header {
    padding: calc(6px + env(safe-area-inset-top)) 12px 6px 4px;
    gap: 4px;
    min-height: 60px;
  }
  .phone aside {
    grid-row: auto;
    border: 0;
  }
  .phone .tabs {
    padding: 8px var(--gut) 6px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .phone .tabs :global([role='radiogroup']) {
    flex-wrap: nowrap;
  }
  .phone .scroll {
    padding-inline: var(--gut);
  }
  .phone footer {
    padding: 0 var(--gut) env(safe-area-inset-bottom);
  }
  @media (max-width: 1180px) and (min-width: 760px) {
    main {
      --side: 300px;
    }
    header {
      gap: 6px;
      padding-right: 12px;
    }
    .grp + .grp {
      padding-left: 6px;
    }
    .name {
      min-width: 90px;
    }
    header :global(button) {
      --ctl: 40px;
    }
  }
  @media (max-width: 1180px) and (min-width: 760px) and (pointer: coarse) {
    header {
      gap: 2px;
      padding: 0 8px 0 4px;
    }
    .grp + .grp {
      padding-left: 2px;
    }
    .name {
      min-width: 72px;
    }
    header :global(button) {
      --ctl: 44px;
    }
    header :global(.b) {
      padding: 0 14px;
    }
  }
</style>
