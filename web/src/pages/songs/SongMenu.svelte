<!--
  Menu for one song: on a computer, right-click or the menu key opens it next to the cursor; on a
  phone, long press opens it from the bottom. It works on any list row that has data-song.
-->
<script lang="ts">
  import {
    ArrowUpToLine,
    BookmarkPlus,
    ExternalLink,
    Heart,
    Info,
    ListPlus,
    Package,
    Pencil,
    SquareCheck,
    Target,
    Trash2,
    Trophy,
  } from '@lucide/svelte';
  import { onMount, tick as painted } from 'svelte';
  import { go } from '@/app/router.svelte';
  import { api, type Song } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import { listen } from '@/app/queue/sound.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Export from '../playlists/Export.svelte';
  import { tick } from '../remote/haptic';
  import { mayInsert } from './extra';
  import { lib } from './library.svelte';
  import { pageOf, siteName, siteOf } from '../import/servers.svelte';
  import { hitOf, online } from './online.svelte';

  let { phone, onadd }: { phone: boolean; onadd: (s: Song, next: boolean) => void } = $props();
  const HOLD = 450,
    SLIP = 10,
    GAP = 8;
  let song = $state.raw<Song | null>(null),
    open = $state(false),
    sheet = $state(false),
    listing = $state(false),
    packing = $state(false),
    remove = $state(false),
    busy = $state(false),
    at = $state({ x: 0, y: 0 }),
    box = $state<HTMLElement>(),
    back: HTMLElement | null = null;

  type Item = {
    icon: typeof Info;
    label: string;
    keys?: string;
    off?: boolean;
    bad?: boolean;
    run: () => void;
  };
  const groups = $derived.by((): Item[][] => {
    const s = song;
    if (!s) return [];
    const h = hitOf(s),
      stuck = h && (!!online.spot(h) || online.busy(h) || !!online.why(h));
    if (h)
      return [
        [
          {
            icon: ListPlus,
            label: online.verb(h),
            keys: 'Enter',
            off: !!stuck,
            run: () => onadd(s, false),
          },
        ],
        ...(pageOf(h)
          ? [
              [
                {
                  icon: ExternalLink,
                  label: t('songs.web.open', { p: siteName(siteOf(h)) }),
                  run: () => window.open(h.url, '_blank', 'noreferrer'),
                },
              ],
            ]
          : []),
      ];
    const me = session.me?.profile,
      member = !!me && !session.isGuest && !s.away,
      simple = s.mode === 'simple',
      fav = session.isFavorite(s.id),
      off = !canQueue(s);
    return [
      [
        { icon: ListPlus, label: t('songs.add'), keys: 'Enter', off, run: () => onadd(s, false) },
        ...(mayInsert()
          ? [
              {
                icon: ArrowUpToLine,
                label: t('songs.add_next'),
                keys: 'Shift Enter',
                off,
                run: () => onadd(s, true),
              },
            ]
          : []),
        ...(!simple && s.readiness.lyrics
          ? [
              {
                icon: Target,
                label: t('editor.info.practice'),
                off,
                run: () => {
                  const to = `/stage?song=${encodeURIComponent(s.id)}&practice=1`;
                  listen.gate({ song: { id: s.id, title: s.title }, to }, () => {
                    room.enqueue(s, { next: true });
                    go(to);
                  });
                },
              },
            ]
          : []),
      ],
      [
        ...(me
          ? [
              {
                icon: Heart,
                label: fav ? t('songs.unfavorite') : t('songs.favorite'),
                run: () => void session.toggleFavorite(s.id).catch(fail),
              },
              { icon: BookmarkPlus, label: t('playlists.add_to'), run: () => (listing = true) },
            ]
          : []),
        {
          icon: SquareCheck,
          label: t('songs.pick.start'),
          run: () => {
            lib.picking = true;
            lib.picked.set(s.id, s);
          },
        },
      ],
      [
        { icon: Info, label: t('songs.details'), run: () => go(`/songs/${s.id}`) },
        ...(simple
          ? []
          : [
              {
                icon: Trophy,
                label: t('songs.leaderboard'),
                run: () => go(`/songs/${s.id}/ranking`),
              },
            ]),
        ...(member
          ? [{ icon: Pencil, label: t('songs.edit'), run: () => go(`/songs/${s.id}/edit`) }]
          : []),
        ...(member && s.readiness.playable
          ? [{ icon: Package, label: t('playlists.exp.title'), run: () => (packing = true) }]
          : []),
      ],
      (session.isOwner && !s.away) || (member && s.added_by === me?.id)
        ? [{ icon: Trash2, label: t('editor.info.delete'), bad: true, run: () => (remove = true) }]
        : [],
    ].filter((g) => g.length);
  });
  const fail = (e: unknown) => toast(errorText(e), 'bad');

  /** Open next to (x, y); go left or up when it does not fit. */
  async function show(s: Song, x: number, y: number) {
    song = s;
    if (phone) {
      sheet = true;
      return;
    }
    back = document.activeElement as HTMLElement | null;
    open = true;
    at = { x, y };
    await painted();
    if (!box) return;
    box.showPopover();
    const { offsetWidth: w, offsetHeight: h } = box,
      right = document.documentElement.clientWidth;
    at = {
      x: Math.max(GAP, x + w + GAP > right ? x - w : x),
      y: Math.max(GAP, Math.min(y, innerHeight - h - GAP)),
    };
    items()[0]?.focus({ preventScroll: true });
  }
  function hide(refocus = true) {
    if (!open) return;
    open = false;
    if (refocus) back?.focus?.({ preventScroll: true });
  }
  const items = () => [...(box?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? [])];
  function run(i: Item) {
    sheet = false;
    hide(false);
    i.run();
  }
  function onkeydown(e: KeyboardEvent) {
    const l = items(),
      i = l.indexOf(document.activeElement as HTMLElement),
      to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: l.length - 1 }[e.key];
    e.stopPropagation();
    if (e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      const next = groups[0].find((x) => x.keys === 'Shift Enter' && !x.off);
      if (next) run(next);
      return;
    }
    if (to !== undefined) {
      e.preventDefault();
      l[(to + l.length) % l.length]?.focus();
    } else if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      hide();
    }
  }

  const rowOf = (e: Event) =>
      (e.target as Element | null)?.closest?.<HTMLElement>('[data-song]') ?? null,
    songOf = (r: HTMLElement) => lib.rows.find((s) => s.id === r.dataset.song);
  const free = () => !lib.picking && !document.querySelector('dialog[open]');
  /**
   * Right-click, or the keyboard menu key: when not pointing at a row, use the selected song. Text
   * fields keep the browser's menu.
   */
  function oncontextmenu(e: MouseEvent) {
    if (e.defaultPrevented) return;
    if (eat) return e.preventDefault();
    if (!free()) return;
    if (box?.contains(e.target as Node)) return e.preventDefault();
    const row = rowOf(e),
      typed = e.button !== 2 && (e as PointerEvent).pointerType !== 'touch';
    if (
      !row &&
      (!typed || phone || (e.target as Element).matches?.('input, textarea, [data-song] *'))
    )
      return;
    const s = row ? songOf(row) : lib.song;
    if (!s) return;
    e.preventDefault();
    if (phone && !typed) return void hold(s);
    const r = typed ? document.getElementById(`opt-${s.id}`)?.getBoundingClientRect() : null;
    void show(s, r ? Math.max(r.left, 0) + 48 : e.clientX, r ? r.bottom - 12 : e.clientY);
  }
  // iPhone does not send a context menu event on long press, so time it manually. A moving finger
  // means scrolling.
  let timer: ReturnType<typeof setTimeout> | undefined,
    from = { x: 0, y: 0 },
    eat = false;
  function hold(s: Song, x = 0, y = 0) {
    clearTimeout(timer);
    if (sheet || open) return;
    eat = true;
    tick(12);
    void show(s, x, y);
  }
  onMount(() => {
    const down = (e: PointerEvent) => {
      eat = false;
      clearTimeout(timer);
      if (open && !box?.contains(e.target as Node)) hide(false);
      if (e.pointerType !== 'touch' || !e.isPrimary || !free()) return;
      const row = rowOf(e),
        s = row && songOf(row);
      if (!s) return;
      from = { x: e.clientX, y: e.clientY };
      timer = setTimeout(() => hold(s, from.x, from.y), HOLD);
    };
    const move = (e: PointerEvent) => {
        if (Math.hypot(e.clientX - from.x, e.clientY - from.y) > SLIP) clearTimeout(timer);
      },
      stop = () => clearTimeout(timer);
    /**
     * The click on releasing a long press does not count: it neither selects the song nor presses
     * the menu that just opened.
     */
    const click = (e: MouseEvent) => {
      if (!eat) return;
      eat = false;
      e.preventDefault();
      e.stopPropagation();
    };
    const away = () => hide(false),
      on = { capture: true } as const;
    addEventListener('pointerdown', down, on);
    addEventListener('pointermove', move, on);
    addEventListener('pointerup', stop, on);
    addEventListener('pointercancel', stop, on);
    addEventListener('click', click, on);
    addEventListener('wheel', away, { passive: true, capture: true });
    addEventListener('resize', away);
    addEventListener('blur', away);
    return () => {
      stop();
      removeEventListener('pointerdown', down, on);
      removeEventListener('pointermove', move, on);
      removeEventListener('pointerup', stop, on);
      removeEventListener('pointercancel', stop, on);
      removeEventListener('click', click, on);
      removeEventListener('wheel', away, on);
      removeEventListener('resize', away);
      removeEventListener('blur', away);
    };
  });

  async function del() {
    const s = song;
    if (!s) return;
    busy = true;
    try {
      await api.deleteSong(s.id);
      lib.removed(s.id);
      toast(t('editor.info.deleted', { title: s.title }));
      remove = false;
    } catch (e) {
      fail(e);
    }
    busy = false;
  }
</script>

<svelte:window {oncontextmenu} />

{#snippet row(i: Item, menu: boolean)}
  <button
    type="button"
    role={menu ? 'menuitem' : undefined}
    class={{ bad: i.bad }}
    disabled={i.off}
    onclick={() => run(i)}
    onpointerenter={(e) => {
      if (menu && !i.off) e.currentTarget.focus({ preventScroll: true });
    }}
  >
    <i.icon size={20} /><span>{i.label}</span>{#if menu && i.keys}<kbd>{i.keys}</kbd>{/if}
  </button>
{/snippet}

{#if open && song}
  <div
    bind:this={box}
    class="pop glass"
    popover="manual"
    role="menu"
    tabindex="-1"
    aria-label={song.title}
    style:left="{at.x}px"
    style:top="{at.y}px"
    {onkeydown}
  >
    <p class="cut">{song.title}</p>
    {#each groups as g, n (n)}<div role="group">
        {#each g as i (i.label)}{@render row(i, true)}{/each}
      </div>{/each}
  </div>
{/if}
<Sheet bind:open={sheet} title={song?.title ?? ''} center>
  {#each groups as g, n (n)}<div class="touch">
      {#each g as i (i.label)}{@render row(i, false)}{/each}
    </div>{/each}
</Sheet>

{#if song}
  <AddToPlaylist bind:open={listing} songs={[song]} />
  <Export bind:open={packing} songs={[song]} />
  <Sheet bind:open={remove} title={t('editor.info.delete')} center>
    <p>{t('editor.info.delete_text', { title: song.title })}</p>
    {#snippet footer()}<Button variant="ghost" onclick={() => (remove = false)}>
        {t('common.cancel')}
      </Button><Button variant="danger" {busy} onclick={del}>
        {t('editor.info.delete')}
      </Button>{/snippet}
  </Sheet>
{/if}

<style>
  .pop {
    position: fixed;
    inset: auto;
    margin: 0;
    width: max-content;
    min-width: calc(240px * var(--scale));
    max-width: min(360px, calc(100vw - 16px));
    max-height: calc(100dvh - 16px);
    overflow: auto;
    padding: 6px;
    border-radius: min(16px, var(--radius-lg));
    color: var(--ink);
    background: #1a1a1e;
    animation: in 0.14s var(--ease);
  }
  @keyframes in {
    from {
      opacity: 0;
      scale: 0.97;
    }
  }
  p.cut {
    padding: 6px 12px 8px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  [role='group'] + [role='group'],
  .touch + .touch {
    margin-top: 5px;
    padding-top: 5px;
    border-top: 1px solid var(--line);
  }
  button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: calc(40px * var(--scale));
    padding: 0 12px;
    border-radius: 10px;
    text-align: left;
    font-weight: 500;
  }
  button > :global(svg) {
    flex: none;
    color: var(--ink-2);
  }
  span {
    flex: 1;
  }
  kbd {
    font: inherit;
    font-size: var(--t-xs);
    color: var(--ink-2);
    margin-left: 24px;
  }
  .pop button:focus {
    background: var(--fill-2);
    outline: 0;
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .bad,
  .bad > :global(svg) {
    color: #ffb4a8;
  }
  .touch {
    margin: 0 -12px;
  }
  .touch button {
    min-height: 52px;
    font-weight: 700;
  }
  .touch button:active {
    background: var(--fill);
  }
</style>
