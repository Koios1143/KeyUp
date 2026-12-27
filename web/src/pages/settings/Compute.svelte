<script lang="ts">
  import { Trash2 } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import {
    compute,
    type ComputeHostState,
    type ComputePlaylist,
    type ComputeSync,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { eta } from '../import/parse';
  import Confirm from './Confirm.svelte';
  import { models } from './modelStore.svelte';
  import Pair from './Pair.svelte';
  import Row from './Row.svelte';
  import { errorText, store } from './store.svelte';
  import Switch from './Switch.svelte';
  /**
   * Processing by other computers: pairing, each one's status, and downloading before going out.
   * When the same computer changes its URL, pairing again replaces the old entry.
   */
  const MAX = 8;
  const hosts = $derived(store.s!.models.compute_hosts),
    other = $derived(store.s!.library_host ?? null);
  /**
   * A computer already paired as the library host that is not yet processing new songs for this
   * one.
   */
  const spare = $derived(other && !hosts.some((h) => h.url === other.url) ? [other] : []);
  let ask = $state(false),
    who = $state.raw<{ url: string; name: string } | null>(null),
    adding = $state(false);
  let states = $state.raw<ComputeHostState[] | null>(null),
    error = $state<string | null>(null),
    testing = $state(false);
  let lists = $state.raw<ComputePlaylist[] | null>(null),
    listError = $state<string | null>(null),
    sync = $state.raw<ComputeSync | null>(null),
    picked = $state.raw<Set<string>>(new Set()),
    starting = $state(false);
  const active = $derived(sync?.state === 'running' || sync?.state === 'waiting'),
    chosen = $derived((lists ?? []).filter((l) => picked.has(l.id) && l.missing)),
    size = $derived(chosen.reduce((n, l) => n + l.missing_bytes, 0)),
    songs = $derived(chosen.reduce((n, l) => n + l.missing, 0)),
    free = $derived((models.hw?.disk_free_gb ?? Infinity) * 1024 ** 3);
  const left = $derived.by(() => {
    if (!sync?.eta_ms) return '';
    const e = eta(sync.eta_ms);
    return t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) });
  });

  async function check() {
    if (testing) return;
    testing = true;
    try {
      states = await compute.hosts();
      error = null;
    } catch (e) {
      states = null;
      error = errorText(e);
    }
    testing = false;
  }
  async function loadLists() {
    try {
      lists = await compute.playlists();
      listError = null;
    } catch (e) {
      listError = errorText(e);
    }
  }
  async function remove(h: { url: string; name: string }) {
    try {
      await compute.removeHost(h.url);
      await store.load();
      toast(t('settings.compute.removed', { name: h.name || h.url }));
      states = states?.filter((x) => x.url !== h.url) ?? null;
      lists = null;
      if (hosts.length) {
        check();
        loadLists();
      } else {
        sync = null;
        picked = new Set();
      }
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  /** One-line description: GPU, number of songs being processed, version. */
  const about = ({ jobs, status: s }: ComputeHostState) => {
    const rest = Math.max(0, (s.busy ?? s.queued) - jobs);
    return [
      s.gpu ?? t('settings.compute.no_gpu'),
      ...(jobs ? [t('settings.compute.working', { n: jobs })] : []),
      ...(rest
        ? [t(jobs ? 'settings.compute.others' : 'settings.compute.queued', { n: rest })]
        : jobs
          ? []
          : [t('settings.compute.free')]),
      t('settings.compute.version', { v: s.version }),
    ].join(t('common.sep.comma'));
  };
  /** Explain the reason when it is more than a failure to connect. */
  const why = (s?: ComputeHostState) => {
    const c = s?.status.error?.code;
    return c && c !== 'offline' ? t(`error.${c}`) : null;
  };
  const rows = $derived(hosts.map((h) => ({ h, s: states?.find((x) => x.url === h.url) })));
  const names = (l: { name: string }[]) => l.map((h) => h.name).join(t('common.sep.and'));
  async function start(ids: string[]) {
    starting = true;
    try {
      sync = await compute.startSync(ids);
      poll();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    starting = false;
  }
  async function stop() {
    try {
      await compute.stopSync();
      sync = await compute.sync();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  let timer: ReturnType<typeof setTimeout>,
    alive = true;
  /**
   * Update every 1.5 seconds while downloading; when finished, reload how many songs each playlist
   * still lacks.
   */
  async function poll() {
    clearTimeout(timer);
    const was = active;
    try {
      sync = await compute.sync();
    } catch {
      /* Try again next round. */
    }
    if (!alive) return;
    if (active) timer = setTimeout(poll, 1500);
    else if (was) {
      picked = new Set();
      loadLists();
      models.hardware();
    }
  }
  onMount(() => {
    if (hosts.length) {
      check();
      loadLists();
      poll();
    }
    const every = setInterval(() => {
      if (hosts.length && !document.hidden) check();
    }, 5000);
    return () => {
      alive = false;
      clearTimeout(timer);
      clearInterval(every);
    };
  });
  const toggle = (id: string) => {
    const s = new Set(picked);
    if (!s.delete(id)) s.add(id);
    picked = s;
  };
</script>

<Row id="compute" stack>
  {#if hosts.length}
    <ul>
      {#each rows as { h, s } (h.url)}<li class="host">
          <div>
            <b>{h.name || h.url}</b><small class="num">{h.url}</small>
            {#if s?.status.online}<small class="ok">{t('settings.compute.online')}</small><small
                class="num"
              >
                {about(s)}
              </small>{#if s.status.path.length > 1}<small>
                  {t('settings.compute.via', {
                    path: s.status.path.map((x) => x.name).join(' → '),
                  })}
                </small>{:else if s.status.hosts.length}<small>
                  {t('settings.compute.split', { names: names(s.status.hosts) })}
                </small>{/if}{#if !s.status.process}<small class="bad">
                  {t('settings.compute.closed_process')}
                </small>{/if}
            {:else if s || error}<small class="bad" role="alert">
                {t('settings.compute.offline')}{#if error || why(s)}{t('common.sep.colon')}{error ??
                    why(s)}{/if}
              </small>{:else}<small>{t('settings.compute.testing')}</small>{/if}
          </div>
          <IconButton
            label="{t('settings.compute.remove')}{t('common.sep.colon')}{h.name || h.url}"
            onclick={() => {
              who = h;
              ask = true;
            }}
          >
            <Trash2 size={20} />
          </IconButton>
        </li>{/each}
    </ul>
    {#if hosts.length >= MAX}<p class="dim">{t('settings.compute.full', { n: MAX })}</p>
    {:else if adding}<div class="add">
        <Pair
          job="process"
          known={spare}
          onpaired={() => {
            adding = false;
            check();
            loadLists();
          }}
        />
      </div>{/if}
    <div class="act">
      {#if hosts.length < MAX}<Button onclick={() => (adding = !adding)}>
          {t(adding ? 'common.cancel' : 'settings.compute.add')}
        </Button>{/if}<Button variant="ghost" busy={testing && !states} onclick={check}>
        {t('settings.compute.test')}
      </Button>
    </div>
  {:else}
    <Pair
      job="process"
      known={spare}
      onpaired={() => {
        check();
        loadLists();
      }}
    />
  {/if}
  <details>
    <summary>{t('settings.compute.diff')}</summary>
    <p>{t('settings.compute.diff_1')}</p>
    <p>{t('settings.compute.diff_2')}</p>
  </details>
</Row>
{#if hosts.length}
  <Switch
    id="prefer"
    checked={store.s!.models.prefer_hosts}
    onchange={(v) => store.save({ models: { prefer_hosts: v } })}
  />
  {#if !other}<Row id="offline" stack>
      {#if sync && sync.state !== 'done'}
        <div class="sync">
          <p class="num" role="status">
            <b>{t(`settings.compute.sync_${sync.state}`)}</b>{t('settings.compute.sync_n', {
              done: sync.done,
              total: sync.total,
              a: bytes(sync.bytes_done),
              b: bytes(sync.bytes_total),
            })}{#if left && sync.state === 'running'}　{left}{/if}
          </p>
          <i
            role="progressbar"
            aria-label={t('settings.items.offline.l')}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round((sync.bytes_done / (sync.bytes_total || 1)) * 100)}
          >
            <u style:transform="scaleX({sync.bytes_done / (sync.bytes_total || 1)})"></u>
          </i>
          {#if sync.error && sync.state === 'failed'}<p class="bad" role="alert">
              {t(`error.${sync.error.code}`)}
            </p>{/if}
          <div>
            {#if active}<Button onclick={stop}>{t('settings.compute.stop')}</Button>{:else}<Button
                variant="primary"
                busy={starting}
                onclick={() => start(sync!.playlist_ids)}
              >
                {t('settings.compute.resume')}
              </Button>{/if}
          </div>
        </div>
      {/if}
      {#if listError}<p>
          {t('settings.compute.lists_failed')}{t('common.sep.colon')}{listError}
          <Button onclick={loadLists}>{t('common.retry')}</Button>
        </p>
      {:else if !lists}<p class="dim">{t('common.loading')}</p>
      {:else if !lists.length}<p class="dim">{t('settings.compute.no_lists')}</p>
      {:else}<ul>
          {#each lists as l (l.host + l.id)}<li>
              <label class={{ off: !l.missing }}>
                <input
                  type="checkbox"
                  checked={picked.has(l.id) && l.missing > 0}
                  disabled={!l.missing || active}
                  onchange={() => toggle(l.id)}
                /><span class="cut">
                  {l.name}{#if hosts.length > 1}<em>{l.host}</em>{/if}
                </span><small class="num">
                  {l.missing
                    ? t('settings.compute.missing', {
                        n: l.count,
                        m: l.missing,
                        size: bytes(l.missing_bytes),
                      })
                    : t('settings.compute.have', { n: l.count })}
                </small>
              </label>
            </li>{/each}
        </ul>
        {#if size > free}<p class="bad" role="alert">
            {t('settings.models.no_space', { need: bytes(size), free: bytes(free) })}
          </p>{/if}
        {#if lists.some((l) => l.missing) && !active}<div class="go">
            <Button
              variant="primary"
              busy={starting}
              disabled={!songs || size > free}
              onclick={() => start(chosen.map((l) => l.id))}
            >
              {songs
                ? t('settings.compute.get', { n: songs, size: bytes(size) })
                : t('settings.compute.get_none')}
            </Button>
          </div>{/if}{/if}
    </Row>{/if}
{/if}
<Confirm
  bind:open={ask}
  title={t('settings.compute.remove_ask', { name: who?.name || (who?.url ?? '') })}
  hint={t(hosts.length > 1 ? 'settings.compute.remove_hint' : 'settings.compute.remove_last')}
  action={t('settings.compute.remove')}
  onyes={() => who && remove(who)}
/>

<style>
  p {
    font-size: var(--t-sm);
  }
  .host {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px 24px;
    padding: 12px 0;
    border-top: 1px solid var(--line);
  }
  .host small {
    overflow-wrap: anywhere;
  }
  .add {
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }
  em {
    margin-left: 10px;
    font-style: normal;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  b,
  small {
    display: block;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .ok {
    color: var(--good);
  }
  .bad {
    color: var(--bad);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 14px;
  }
  details {
    margin-top: 14px;
  }
  summary {
    min-height: 44px;
    display: flex;
    align-items: center;
    font-size: var(--t-sm);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  details p {
    max-width: 62ch;
    color: var(--ink-2);
    margin-bottom: 10px;
  }
  li label {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    min-height: 48px;
    border-top: 1px solid var(--line);
    cursor: pointer;
  }
  input[type='checkbox'] {
    width: 22px;
    height: 22px;
    margin: 0;
    accent-color: var(--accent);
  }
  .off {
    cursor: default;
  }
  .off span {
    color: var(--ink-2);
  }
  .go {
    display: flex;
    justify-content: flex-end;
    margin-top: 14px;
  }
  .sync {
    display: grid;
    gap: 10px;
    margin-bottom: 18px;
  }
  .sync b {
    display: inline;
    margin-right: 10px;
  }
  i {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.6s linear;
  }
  @media (max-width: 759px) {
    li label {
      grid-template-columns: auto minmax(0, 1fr);
      padding: 8px 0;
      gap: 2px 14px;
    }
    li small {
      grid-column: 2;
    }
  }
</style>
