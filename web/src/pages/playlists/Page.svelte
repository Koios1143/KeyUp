<script lang="ts">
  import { Plus, Users } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { go } from '@/app/router.svelte';
  import { span } from '@/app/queue/format';
  import { api, ApiFail, type ErrorCode, type Playlist } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { coversOf } from '@/lib/playlists';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { spatial } from '@/lib/ui/spatial';
  import ListForm from './ListForm.svelte';
  import Mosaic from './Mosaic.svelte';

  let lists = $state.raw<Playlist[] | null>(null),
    failed = $state<ErrorCode | null>(null),
    creating = $state(false),
    root = $state<HTMLElement>(),
    timer: ReturnType<typeof setTimeout>;
  const me = $derived(session.me?.profile),
    member = $derived(!!me && me.role !== 'guest');
  const groups = $derived(
    [
      {
        title: t('playlists.mine'),
        list: (lists ?? []).filter((l) => me && l.owner?.id === me.id),
      },
      {
        title: t('playlists.shared'),
        list: (lists ?? []).filter((l) => !me || l.owner?.id !== me.id),
      },
    ].filter((g) => g.list.length),
  );
  async function load() {
    try {
      lists = await api.playlists();
      failed = null;
    } catch (e) {
      if (!lists) failed = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  onMount(() => {
    void load();
    const off = socket.on('playlist_changed', () => {
      clearTimeout(timer);
      timer = setTimeout(load, 250);
    });
    return () => {
      off();
      clearTimeout(timer);
    };
  });
  const facts = (l: Playlist) =>
    [
      l.count
        ? t('playlists.summary', { n: l.count, t: span(l.duration_ms) })
        : t('common.songs_count', { n: 0 }),
      l.ready < l.count ? t('playlists.ready', { ready: l.ready, n: l.count }) : '',
    ]
      .filter(Boolean)
      .join(t('common.sep.comma'));
  const move = spatial(() => root);
</script>

<svelte:head><title>{t('playlists.title')}</title></svelte:head>
<svelte:window onkeydown={move} />

<main class="page" bind:this={root}>
  <header>
    <h1>{t('playlists.title')}</h1>
    {#if member && lists?.length}<Button variant="primary" onclick={() => (creating = true)}>
        <Plus size={20} />{t('playlists.create')}
      </Button>{/if}
  </header>
  {#if failed}<Empty title={t('playlists.load_failed')} hint={t(`error.${failed}`)}>
      {#if failed === 'unauthorized'}<Button variant="primary" href="/login">
          {t('common.sign_in')}
        </Button>{:else}<Button onclick={load}>{t('common.retry')}</Button>{/if}
    </Empty>
  {:else if lists && !lists.length}
    {#if member}<Empty title={t('playlists.empty')} hint={t('playlists.empty_hint')}>
        <Button variant="primary" onclick={() => (creating = true)}>{t('playlists.create')}</Button>
      </Empty>
    {:else if session.isPending}<Empty
        title={t('playlists.empty_guest')}
        hint={t('error.approval_pending')}
      />
    {:else}<Empty title={t('playlists.empty_guest')} hint={t('playlists.sign_in_hint')}>
        <Button href="/login">{t('common.sign_in')}</Button>
      </Empty>{/if}
  {:else if lists}
    {#each groups as g (g.title)}
      <section>
        {#if groups.length > 1 || g.title !== t('playlists.mine')}<h2>{g.title}</h2>{/if}
        <ul>
          {#each g.list as l (l.id)}<li>
              <a href="/playlists/{l.id}">
                <span class="cover"><Mosaic covers={coversOf(l)} /></span><span class="txt">
                  <b class="cut">{l.name}</b><small class="cut num">
                    {facts(l)}
                  </small>{#if l.owner && l.owner.id !== me?.id}<small class="cut">
                      {[
                        t('playlists.by', { name: l.owner.name }),
                        l.collaborative ? t('playlists.vis.open') : '',
                      ]
                        .filter(Boolean)
                        .join(t('common.sep.comma'))}
                    </small>{:else if l.shared}<small class="vis">
                      <Users size={14} />{t(
                        l.collaborative ? 'playlists.vis.open' : 'playlists.vis.shared',
                      )}
                    </small>{/if}
                </span>
              </a>
            </li>{/each}
        </ul>
      </section>
    {/each}
  {:else}<p class="dim" role="status">{t('common.loading')}</p>{/if}
</main>
<ListForm bind:open={creating} onsaved={(l) => go(`/playlists/${l.id}`)} />

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: var(--ctl);
    margin-bottom: 20px;
  }
  h2 {
    margin-bottom: 10px;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, calc(360px * var(--scale))), 1fr));
    gap: 6px 40px;
  }
  a {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 9px 0;
  }
  .cover {
    width: calc(88px * var(--scale));
    flex: none;
  }
  .txt {
    flex: 1;
  }
  b {
    display: block;
    font-size: var(--t-lg);
    font-weight: 700;
    line-height: 1.35;
  }
  a:hover b {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .vis {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  @media (max-width: 759px) {
    .cover {
      width: 68px;
    }
    a {
      gap: 14px;
      padding: 6px 0;
    }
    b {
      font-size: 17px;
    }
  }
</style>
