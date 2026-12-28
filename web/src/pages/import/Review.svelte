<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import type { ImportJob } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import {
    brief,
    confirm,
    confirmMany,
    discard,
    editOf,
    relyriced,
    sendable,
  } from './confirm.svelte';
  import ReviewSong from './ReviewSong.svelte';
  import { reviews } from './reviews.svelte';
  /**
   * Roughly check the title, artist and lyrics before adding to the library. One song is expanded
   * at a time; after confirming, the next one opens.
   */
  const LIMIT = 12,
    list = $derived(reviews.mine);
  let all = $state(false),
    busy = $state(false),
    root = $state<HTMLElement>();
  /** undefined: not chosen yet, expand the first; null: all collapsed. */
  let opened = $state<string | null | undefined>(undefined);
  const cur = $derived(
    opened === null ? null : ((list.find((j) => j.id === opened) ?? list[0])?.id ?? null),
  );
  /**
   * Songs with doubts are not preselected. Once a tick has been changed, the user's choice wins.
   */
  let picks = $state.raw<Map<string, boolean>>(new Map());
  const on = (j: ImportJob) => picks.get(j.id) ?? !j.review!.doubts.length,
    /** Those without a title or artist must be expanded and filled in first. */
    ok = (j: ImportJob) => sendable(j.review!, editOf(j.id)),
    able = $derived(list.filter(ok)),
    picked = $derived(able.filter(on));
  const pick = (l: ImportJob[], v: boolean) =>
    (picks = new Map([...picks, ...l.map((j) => [j.id, v] as const)]));
  const shown = $derived(
    all ? list : list.slice(0, Math.max(LIMIT, list.findIndex((j) => j.id === cur) + 1)),
  );
  onMount(() => {
    if (reviews.jump) {
      reviews.jump = false;
      root?.scrollIntoView({ block: 'start' });
    }
  });

  const bad = (e: Event) => ((e.currentTarget as HTMLElement).style.visibility = 'hidden');
  const source = (j: ImportJob) => {
    const r = j.review!,
      e = editOf(j.id);
    return relyriced(e)
      ? t('import.review.changed')
      : r.lyrics
        ? t('import.review.from', { name: t(`editor.origin.${r.lyrics.origin}`) })
        : '';
  };
  const work = (j: ImportJob) =>
    j.state === 'done'
      ? t('import.review.processed')
      : j.state === 'queued'
        ? t('import.queued')
        : t('import.review.processing', { n: Math.round(j.progress * 100) });
  /**
   * After expanding, put focus on the title; on touch devices that would open the keyboard, so use
   * the collapse button instead.
   */
  async function show(id: string | null, back?: string) {
    opened = id;
    await tick();
    const at = root?.querySelector<HTMLElement>(`[data-id="${id ?? back}"]`),
      touch = !matchMedia('(hover: hover)').matches;
    (at?.querySelector<HTMLElement>(id && !touch ? 'input[name=title]' : '.toggle') ?? root)?.focus(
      { preventScroll: true },
    );
    if (id)
      at?.scrollIntoView({
        block: 'nearest',
        behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth',
      });
  }
  /** Remember the next one before this one is confirmed or removed. */
  async function then(j: ImportJob, act: (j: ImportJob) => Promise<boolean>) {
    const i = list.findIndex((x) => x.id === j.id),
      next = (list[i + 1] ?? list[i - 1])?.id;
    if ((await act(j)) && next) await show(next);
  }
  async function many() {
    busy = true;
    await confirmMany(picked);
    busy = false;
    await tick();
    if (list.length) root?.focus({ preventScroll: true });
  }
</script>

{#if list.length}
  <section id="confirm" bind:this={root} tabindex="-1" aria-label={t('import.review.title')}>
    <header><h2>{t('import.review.title')}<span class="num">{list.length}</span></h2></header>
    <p>{t('import.review.hint')}</p>
    {#if list.length > 1}<div class="top">
        <label>
          <input
            type="checkbox"
            checked={able.length > 0 && picked.length === able.length}
            indeterminate={picked.length > 0 && picked.length < able.length}
            disabled={busy || !able.length}
            onchange={() => pick(able, picked.length < able.length)}
          />{t('import.batch.all')}
        </label><Button {busy} disabled={!picked.length} onclick={many}>
          {picked.length
            ? t('import.review.confirm_n', { n: picked.length })
            : t('import.review.confirm_none')}
        </Button>
      </div>{/if}
    <ul class={{ many: list.length > 1 }}>
      {#each shown as j (j.id)}
        {const r = $derived(j.review!),
          e = $derived(editOf(j.id)),
          here = $derived(cur === j.id),
          why = $derived(brief(r, e)),
          name = $derived(e.title ?? (r.title || j.title))}
        <li data-id={j.id} class={{ here }}>
          {#if list.length > 1}<label class="ck">
              <input
                type="checkbox"
                aria-label={t('import.review.pick', { title: name })}
                checked={on(j) && ok(j)}
                disabled={busy || !ok(j)}
                onchange={(x) => pick([j], x.currentTarget.checked)}
              />
            </label>{/if}
          <button
            class="toggle"
            aria-expanded={here}
            onclick={() => show(here ? null : j.id, j.id)}
          >
            {#if !here}<span class="pic">
                {#if j.thumbnail}<img
                    src={j.thumbnail}
                    alt=""
                    loading="lazy"
                    referrerpolicy="no-referrer"
                    onerror={bad}
                  />{:else}<b aria-hidden="true">{[...name][0] ?? ''}</b>{/if}
              </span>{/if}
            <span class="tx">
              {#if here}<small class="num">{work(j)}</small>{:else}<b class="cut">{name}</b><small
                  class="cut"
                >
                  {e.artist ?? r.artist}
                </small>{#if why}<small class="warn">{why}</small>{:else}<small class="cut">
                    {source(j)}
                  </small>{/if}{/if}
            </span>
            {#if !here}<small class="num st">{work(j)}</small>{/if}<ChevronDown
              size={22}
              style="transition:transform .2s;transform:rotate({here ? 180 : 0}deg)"
            /><span class="sr">
              {t(here ? 'import.review.fold' : 'import.review.unfold', { title: name })}
            </span>
          </button>
          {#if here}<div class="full">
              <ReviewSong job={j} onsend={() => then(j, confirm)} ondrop={() => then(j, discard)} />
            </div>{/if}
        </li>
      {/each}
    </ul>
    {#if list.length > LIMIT}<Button
        variant="ghost"
        aria-expanded={all}
        onclick={() => (all = !all)}
      >
        {all ? t('import.fewer') : t('import.review.all', { n: list.length })}
      </Button>{/if}
  </section>
{/if}

<style>
  section {
    scroll-margin-top: calc(var(--nav-h) + 16px);
    outline: 0;
  }
  header {
    display: flex;
    align-items: center;
    min-height: var(--ctl);
  }
  h2 span {
    margin-left: 12px;
    color: var(--ink-2);
    font-weight: 500;
  }
  p {
    max-width: 62ch;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
    margin-top: 10px;
  }
  .top label {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: var(--ctl);
    font-weight: 700;
    cursor: pointer;
  }
  input[type='checkbox'] {
    flex: none;
    width: 22px;
    height: 22px;
    margin: 0;
    accent-color: var(--accent);
    cursor: inherit;
  }
  ul {
    margin-top: 10px;
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    border-top: 1px solid var(--line);
    scroll-margin: calc(var(--nav-h) + 16px) 0 calc(var(--bar-h) + 24px);
  }
  .many li {
    grid-template-columns: auto minmax(0, 1fr);
  }
  .ck {
    display: grid;
    place-items: center start;
    width: 38px;
    min-height: var(--ctl);
    cursor: pointer;
  }
  .full {
    grid-column: -2 / -1;
    padding-bottom: 28px;
  }
  .toggle {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 16px;
    width: 100%;
    min-height: var(--ctl);
    padding: 10px 10px 10px 0;
    text-align: left;
  }
  .here .toggle {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .toggle:hover b {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .pic {
    display: grid;
    place-items: center;
    width: calc(96px * var(--scale));
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--fill-2);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .pic b {
    color: var(--ink-3);
    font-size: 22px;
    font-weight: 900;
  }
  .tx {
    display: grid;
    gap: 1px;
  }
  .tx b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .warn {
    color: var(--warn);
  }
  @media (max-width: 759px) {
    .toggle {
      grid-template-columns: auto minmax(0, 1fr) auto;
      gap: 12px;
    }
    .toggle .st {
      display: none;
    }
    .pic {
      width: 72px;
    }
    .ck {
      width: 34px;
    }
    .many .full {
      grid-column: 1 / -1;
    }
  }
</style>
