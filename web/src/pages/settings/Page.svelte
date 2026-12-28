<script lang="ts">
  import { ChevronLeft, ChevronRight, Search, X } from '@lucide/svelte';
  import { onMount, tick, type Component } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import About from './About.svelte';
  import ApiInfo from './ApiInfo.svelte';
  import Appearance from './Appearance.svelte';
  import Audio from './Audio.svelte';
  import Importing from './Importing.svelte';
  import Library from './Library.svelte';
  import Models from './Models.svelte';
  import Network from './Network.svelte';
  import Party from './Party.svelte';
  import Preview from './Preview.svelte';
  import Scenario from './Scenario.svelte';
  import Scoring from './Scoring.svelte';
  import Share from './Share.svelte';
  import { canOpen, find, SECTIONS, type Found, type SectionId } from './sections';
  import { store } from './store.svelte';
  import Users from './Users.svelte';

  let { params }: { params: Record<string, string> } = $props();
  const VIEW: Partial<Record<SectionId, Component>> = {
    scenario: Scenario,
    audio: Audio,
    scoring: Scoring,
    models: Models,
    share: Share,
    import: Importing,
    appearance: Appearance,
    network: Network,
    party: Party,
    users: Users,
    library: Library,
    api: ApiInfo,
    about: About,
  };
  let phone = $state(matchMedia('(max-width: 759px)').matches),
    q = $state(''),
    input = $state<HTMLInputElement>();
  const owner = $derived(session.isOwner),
    member = $derived(
      !!session.me && !session.isGuest && !session.isPending && !!session.info?.features.public_api,
    ),
    apiOff = $derived(
      params.section === 'api' &&
        !!session.me &&
        !session.isGuest &&
        !session.isPending &&
        session.info?.features.public_api === false,
    ),
    list = $derived(SECTIONS.filter((s) => canOpen(s, owner, member)));
  const asked = $derived(SECTIONS.find((s) => s.id === params.section)),
    cur = $derived(asked ?? (phone ? undefined : list.find((s) => !s.href))),
    blocked = $derived(!!cur && !canOpen(cur, owner, member));
  const found = $derived(find(q, owner, member)),
    View = $derived(cur ? VIEW[cur.id] : null),
    waiting = $derived(!!cur && owner && !cur.open && !store.s);
  onMount(() => {
    const m = matchMedia('(max-width: 759px)'),
      f = () => (phone = m.matches);
    m.addEventListener('change', f);
    return () => m.removeEventListener('change', f);
  });
  $effect(() => {
    if (owner && !store.s && !store.error) store.load();
  });
  const USER = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;
  // When arriving from a search result, scroll to that item and highlight it. Some items appear
  // only after data has loaded.
  $effect(() => {
    const id = router.query.get('f'),
      ready = !waiting;
    if (!id || !ready || !cur) return;
    let n = 0,
      timer: ReturnType<typeof setTimeout>,
      late: ReturnType<typeof setTimeout>;
    // Content above that loads later pushes the item away, so keep following it until the user
    // scrolls.
    const follow = new ResizeObserver(() =>
        document.getElementById(`s-${id}`)?.scrollIntoView({ block: 'center' }),
      ),
      stop = () => {
        clearTimeout(timer);
        clearTimeout(late);
        follow.disconnect();
        for (const e of USER) removeEventListener(e, stop);
      };
    const look = async () => {
      await tick();
      const el = document.getElementById(`s-${id}`);
      if (!el) {
        if (n++ < 12) timer = setTimeout(look, 150);
        return;
      }
      const fold = el.closest('details');
      if (fold) fold.open = true;
      el.scrollIntoView({ block: 'center' });
      el.classList.remove('hit');
      void el.offsetWidth;
      el.classList.add('hit');
      el.querySelector<HTMLElement>('input, select, button, summary')?.focus({
        preventScroll: true,
      });
      for (let up = el.parentElement; up; up = up.parentElement) follow.observe(up);
      late = setTimeout(stop, 4000);
    };
    for (const e of USER) addEventListener(e, stop, { passive: true });
    timer = setTimeout(look, 60);
    return stop;
  });
  function onkeydown(e: KeyboardEvent) {
    const el = e.target as HTMLElement;
    if (
      e.key === '/' &&
      !/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName) &&
      !document.querySelector('dialog[open]')
    ) {
      e.preventDefault();
      input?.focus();
    } else if (e.key === 'Escape' && q && el === input) q = '';
  }
  const open = (f: Found) => {
    q = '';
    go(f.href ?? `/settings/${f.section}?f=${f.id}`);
  };
  $effect(() => {
    if (asked?.href) go(asked.href, true);
  });
</script>

<svelte:head>
  <title
    >{cur
      ? `${t(`settings.section.${cur.id}`)}${t('common.sep.colon')}${t('settings.title')}`
      : t('settings.title')}</title
  >
</svelte:head>
<svelte:window {onkeydown} />

{#snippet search()}
  <label class="search">
    <Search size={20} /><input
      bind:this={input}
      bind:value={q}
      type="search"
      placeholder={t('settings.search')}
      aria-label={t('settings.search')}
      autocomplete="off"
      spellcheck="false"
      onkeydown={(e) => {
        if (e.key === 'Enter' && !e.isComposing && found[0]) open(found[0]);
      }}
    />{#if q}<IconButton
        label={t('settings.clear')}
        onclick={() => {
          q = '';
          input?.focus();
        }}
      >
        <X size={18} />
      </IconButton>{/if}
  </label>
{/snippet}
{#snippet results()}
  {#if found.length}<ul class="found" aria-label={t('settings.search_count', { n: found.length })}>
      {#each found as f (f.section + f.id)}<li>
          <button onclick={() => open(f)}>
            <span><b>{f.label}</b><small>{f.hint}</small></span><em>
              {t(`settings.section.${f.section}`)}
            </em>
          </button>
        </li>{/each}
    </ul>
  {:else}<p class="dim none">{t('settings.search_none', { q: q.trim() })}</p>{/if}
{/snippet}
{#snippet body()}
  {#if blocked && apiOff}<Empty title={t('settings.api_off')} hint={t('settings.api_off_hint')}>
      <Button href="/settings">{t('settings.back')}</Button>
    </Empty>
  {:else if blocked}<Empty title={t('settings.owner_only')} hint={t('settings.owner_only_hint')}>
      <Button href="/login">{t('common.sign_in')}</Button><Button
        variant="ghost"
        href="/settings/appearance"
      >
        {t('settings.open_appearance')}
      </Button>
    </Empty>
  {:else if waiting}{#if store.error}<Empty title={t('settings.load_failed')} hint={store.error}>
        <Button onclick={() => store.load()}>{t('common.retry')}</Button>
      </Empty>{:else}<div class="skel" aria-label={t('common.loading')}>
        {#each { length: 6 }, i (i)}<i></i>{/each}
      </div>{/if}
  {:else if View}{#key cur?.id}<div class="set"><View /></div>{/key}{/if}
{/snippet}

{#if phone}
  <main class="page phone">
    {#if !cur}
      <h1>{t('settings.title')}</h1>
      {@render search()}
      {#if q.trim()}{@render results()}{:else}<ul class="menu">
          {#each list as s (s.id)}<li>
              <a href={s.href ?? `/settings/${s.id}`}>
                <s.icon size={22} /><span>
                  <b>{t(`settings.section.${s.id}`)}</b><small>
                    {t(`settings.about_section.${s.id}`)}
                  </small>
                </span><ChevronRight size={20} />
              </a>
            </li>{/each}
        </ul>{/if}
      {#if !owner}<p class="dim foot">{t('settings.owner_only_hint')}</p>{/if}
    {:else}
      <header class="back">
        <IconButton label={t('common.back')} onclick={() => go('/settings')}>
          <ChevronLeft />
        </IconButton>
        <h1>{t(`settings.section.${cur.id}`)}</h1>
      </header>
      {#if cur.id === 'appearance'}<div class="stick"><Preview /></div>{/if}
      {@render body()}
    {/if}
  </main>
{:else}
  <main class="wide">
    <nav aria-label={t('settings.title')}>
      <h1>{t('settings.title')}</h1>
      {@render search()}
      <ul>
        {#each list as s (s.id)}<li>
            <a
              href={s.href ?? `/settings/${s.id}`}
              aria-current={cur?.id === s.id && !q.trim() ? 'page' : undefined}
              onclick={() => (q = '')}
            >
              <s.icon size={20} />{t(`settings.section.${s.id}`)}
            </a>
          </li>{/each}
      </ul>
    </nav>
    <section class={{ two: cur?.id === 'appearance' && !q.trim() }}>
      {#if q.trim()}<h2 class="num">{t('settings.search_count', { n: found.length })}</h2>
        {@render results()}
      {:else if cur}<div class="col">
          {#if !blocked}<h2>{t(`settings.section.${cur.id}`)}</h2>
            <p class="dim lead">{t(`settings.about_section.${cur.id}`)}</p>{/if}{@render body()}
        </div>
        {#if cur.id === 'appearance'}<aside><Preview /></aside>{/if}{/if}
    </section>
  </main>
{/if}

<style>
  .wide {
    display: grid;
    grid-template-columns: calc(232px * var(--scale)) minmax(0, 1fr);
    gap: calc(64px * var(--scale));
    max-width: calc(1280px * var(--scale) + var(--gut) * 2);
    margin: 0 auto;
    padding: calc(var(--nav-h) + 24px) var(--gut) calc(var(--bar-h) + 80px);
  }
  nav {
    position: sticky;
    top: calc(var(--nav-h) + 24px);
    align-self: start;
    max-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 40px);
    overflow-y: auto;
    scrollbar-width: none;
    display: grid;
    gap: 14px;
    padding: 3px 3px 3px 17px;
    margin: -3px -3px -3px -17px;
  }
  nav a {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: var(--ctl);
    padding: 0 14px;
    margin: 0 -14px 0 0;
    border-radius: 12px;
    font-weight: 700;
    color: var(--ink-2);
    transition:
      background 0.18s,
      color 0.18s;
  }
  nav a:hover {
    color: var(--ink);
    background: var(--fill);
  }
  nav a[aria-current] {
    color: var(--ink);
    background: var(--fill-2);
  }
  nav ul {
    margin-left: -14px;
    padding-right: 14px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    height: calc(48px * var(--scale));
    padding: 0 2px 0 14px;
    border-radius: 12px;
    background: var(--fill);
  }
  .search:focus-within {
    background: var(--fill-2);
    outline: 2px solid rgb(255 255 255 / 0.6);
  }
  nav .search {
    margin: 0 0 0 -14px;
  }
  .search input {
    flex: 1;
    border: 0;
    background: none;
    outline: 0;
    appearance: none;
    caret-color: var(--accent);
  }
  .search input::placeholder {
    color: var(--ink-2);
  }
  .search input::-webkit-search-cancel-button {
    display: none;
  }
  .col {
    max-width: calc(720px * var(--scale));
  }
  h2 {
    font-size: var(--t-xl);
    font-weight: 900;
  }
  .lead {
    margin: 4px 0 18px;
  }
  .two {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 24px 48px;
  }
  .two aside {
    position: sticky;
    top: calc(var(--nav-h) + 8px);
    z-index: 3;
    order: -1;
    justify-self: start;
    width: min(100%, 520px);
    align-self: start;
    box-shadow: 0 0 0 12px var(--bg);
  }
  @media (min-width: 1240px) {
    .two {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .two aside {
      order: 1;
      width: 100%;
      box-shadow: none;
    }
  }
  .found {
    max-width: calc(720px * var(--scale));
    margin-top: 12px;
  }
  .found button {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    text-align: left;
    padding: 12px 14px;
    margin: 0 -14px;
    border-radius: 12px;
    min-height: 56px;
    box-sizing: content-box;
  }
  .found button:hover {
    background: var(--fill);
  }
  .found b,
  .found small {
    display: block;
  }
  .found small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  em {
    font-style: normal;
    font-size: var(--t-xs);
    color: var(--ink-2);
    white-space: nowrap;
  }
  .none {
    padding: 24px 0;
  }
  .menu {
    margin: 14px 0 0;
  }
  .menu a {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 16px;
    padding: 12px 0;
    min-height: 60px;
  }
  .menu b,
  .menu small {
    display: block;
  }
  .menu small {
    font-size: 14px;
    color: var(--ink-2);
  }
  .menu a > :global(svg:last-child) {
    color: var(--ink-3);
  }
  .phone h1 {
    margin-bottom: 14px;
  }
  .foot {
    font-size: 14px;
    margin-top: 24px;
  }
  .back {
    display: flex;
    align-items: center;
    gap: 4px;
    margin: -8px 0 6px -10px;
  }
  .back h1 {
    margin: 0;
  }
  .stick {
    position: sticky;
    top: 0;
    z-index: 4;
    margin: 0 calc(var(--gut) * -1) 12px;
    padding: 8px var(--gut) 10px;
    background: var(--bg);
  }
  .skel {
    display: grid;
    gap: 28px;
    padding: 20px 0;
  }
  .skel i {
    height: 44px;
    border-radius: 10px;
    background: var(--fill);
  }
  .skel i:nth-child(3n) {
    width: 70%;
  }
  .set :global(h3) {
    font-size: var(--t-lg);
    font-weight: 700;
    margin-top: 28px;
    padding: 24px 0 4px;
    border-top: 1px solid var(--line);
  }
  .set > :global(h3:first-child),
  .set > :global(.where + h3) {
    margin-top: 0;
    padding-top: 6px;
    border: 0;
  }
  .set :global(.hit) {
    animation: hit 1.8s var(--ease);
    border-radius: 12px;
  }
  @keyframes hit {
    0%,
    40% {
      background: var(--fill-2);
      box-shadow: 0 0 0 10px var(--fill-2);
    }
  }
</style>
