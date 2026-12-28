<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiFail, type Cookies, upkeep } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Row from './Row.svelte';
  import { errorText, store } from './store.svelte';

  /**
   * Sign-in status of each site, with cookies.txt import. The server keeps only the part for that
   * site.
   */
  const NAMES = { youtube: 'YouTube', bilibili: 'Bilibili' } as const;
  let list = $state.raw<Cookies[] | null>(null),
    failed = $state<string | null>(null),
    busy = $state<string | null>(null),
    picker = $state<HTMLInputElement>(),
    site: Cookies['platform'] = 'youtube';
  const old = $derived(store.s?.import.cookies_file ?? null),
    day = (ms: number) => new Intl.DateTimeFormat(lang(), { dateStyle: 'medium' }).format(ms);
  const load = async () => {
    failed = null;
    try {
      list = await upkeep.cookies();
    } catch (e) {
      failed = errorText(e);
    }
  };
  onMount(load);
  const choose = (p: Cookies['platform']) => {
    site = p;
    picker?.click();
  };
  async function put(f?: File) {
    if (picker) picker.value = '';
    if (!f) return;
    const name = NAMES[site];
    busy = site;
    try {
      list = await upkeep.putCookies(site, f);
      const c = list.find((x) => x.platform === site);
      if (c?.signed_in) toast(t('settings.import.cookies_saved', { site: name }));
    } catch (e) {
      toast(
        e instanceof ApiFail && e.code === 'invalid_input'
          ? t('settings.import.cookies_bad', { site: name })
          : errorText(e),
        'bad',
      );
    }
    busy = null;
  }
  async function drop(p: Cookies['platform']) {
    busy = p;
    try {
      list = await upkeep.deleteCookies(p);
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    busy = null;
  }
  const status = (c: Cookies) =>
    !c.added_at
      ? t('settings.import.cookies_none')
      : t('settings.import.cookies_added', { date: day(c.added_at) });
  const wrong = (c: Cookies) =>
    !c.added_at
      ? null
      : !c.signed_in
        ? t('settings.import.cookies_anon', { site: NAMES[c.platform] })
        : c.expires_at && c.expires_at < Date.now()
          ? t('settings.import.cookies_expired')
          : null;
</script>

<Row
  id="cookies"
  stack
  note={old || list?.some((c) => c.added_at) ? t('settings.import.cookies_warn') : null}
>
  {#if failed}<p>
      <span class="dim">{failed}</span>
      <Button onclick={load}>{t('common.retry')}</Button>
    </p>
  {:else if !list}<p class="dim">{t('common.loading')}</p>
  {:else}
    <ul>
      {#each list as c (c.platform)}{const bad = $derived(wrong(c))}
        <li>
          <div>
            <b>{NAMES[c.platform]}</b><small>{status(c)}</small>{#if bad}<small class="bad">
                {bad}
              </small>{/if}
          </div>
          <span>
            {#if c.added_at}<Button
                variant="ghost"
                disabled={!!busy}
                aria-label={t('settings.import.cookies_drop_of', { site: NAMES[c.platform] })}
                onclick={() => drop(c.platform)}
              >
                {t('settings.import.cookies_drop')}
              </Button>{/if}<Button
              busy={busy === c.platform}
              aria-label={t('settings.import.cookies_pick_of', { site: NAMES[c.platform] })}
              onclick={() => choose(c.platform)}
            >
              {t(c.added_at ? 'settings.import.cookies_swap' : 'settings.import.cookies_pick')}
            </Button>
          </span>
        </li>
      {/each}
      {#if old}<li>
          <div><b>{t('settings.import.cookies_old')}</b><small>{old}</small></div>
          <span>
            <Button variant="ghost" onclick={() => store.save({ import: { cookies_file: null } })}>
              {t('settings.import.cookies_drop')}
            </Button>
          </span>
        </li>{/if}
    </ul>
  {/if}
  <input
    bind:this={picker}
    class="sr"
    type="file"
    accept=".txt,text/plain"
    tabindex="-1"
    aria-hidden="true"
    onchange={(e) => put(e.currentTarget.files?.[0])}
  />
</Row>

<style>
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
  }
  li:first-child {
    border-top: 0;
    padding-top: 0;
  }
  li > div {
    flex: 1 1 130px;
    min-width: 0;
  }
  b {
    font-weight: 700;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--warn);
    max-width: 60ch;
  }
  span {
    display: flex;
    gap: 8px;
  }
</style>
