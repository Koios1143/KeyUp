<script lang="ts">
  import { onMount } from 'svelte';
  import { compute, type ComputeLibrary, type LibraryDownload } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import Choice from './Choice.svelte';
  import Confirm from './Confirm.svelte';
  import { models } from './modelStore.svelte';
  import Pair from './Pair.svelte';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { errorText, store } from './store.svelte';
  /** Songs stored on another computer: connection, status and download mode. */
  const host = $derived(store.s!.library_host ?? null),
    hosts = $derived(store.s!.models.compute_hosts);
  /**
   * The most GB this computer keeps; null is unlimited. The current value is listed even when it is
   * not one of the presets.
   */
  const SIZES = [5, 10, 20, 50, 100],
    keep = $derived(host?.keep_gb ?? null),
    sizes = $derived([...new Set(keep ? [...SIZES, keep] : SIZES)].sort((a, b) => a - b));
  let v = $state.raw<ComputeLibrary | null>(null),
    ask = $state(false),
    busy = $state(false);
  const free = $derived((models.hw?.disk_free_gb ?? Infinity) * 1024 ** 3),
    tight = $derived(!!v && host?.download === 'all' && v.missing_bytes > free);
  async function load() {
    if (!host) return;
    try {
      v = await compute.library();
    } catch {
      /* Try again next round. */
    }
  }
  async function sync(older = false) {
    busy = true;
    try {
      v = await compute.syncLibrary(older);
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    busy = false;
  }
  async function leave() {
    try {
      await compute.leaveLibrary();
      v = null;
      await store.load();
      toast(t('settings.compute.gone'));
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  onMount(() => {
    load();
    models.hardware();
    const every = setInterval(() => {
      if (!document.hidden) load();
    }, 2000);
    return () => clearInterval(every);
  });
</script>

<Row id="library_at" stack>
  {#if host}
    <div class="host">
      <div>
        <b>{host.name || host.url}</b><small class="num">{host.url}</small>
        {#if v?.online}<small class="ok">{t('settings.compute.online')}</small><small class="num">
            {t('settings.library_host.have', { total: v.total, here: v.here })}
          </small>
        {:else if v?.error}<small class="bad" role="alert">
            {t('settings.compute.offline')}{#if v.error.code !== 'offline'}{t(
                'common.sep.colon',
              )}{t(`error.${v.error.code}`)}{/if}
          </small><small>{t('settings.library_host.still')}</small>{:else}<small>
            {t('settings.compute.testing')}
          </small>{/if}
      </div>
      <div class="act">
        <Button {busy} onclick={() => sync()}>{t('settings.library_host.sync')}</Button><Button
          variant="ghost"
          onclick={() => (ask = true)}
        >
          {t('settings.compute.disconnect')}
        </Button>
      </div>
    </div>
    {#if v?.now}<p class="now num" role="status">
        <span class="cut">
          {t(v.now.upload ? 'settings.library_host.sending' : 'settings.library_host.getting', {
            title: v.now.title,
          })}
        </span><i style:--p={v.now.progress}></i>
      </p>{:else if v?.to_send}<p class="num">
        {t('settings.library_host.to_send', { n: v.to_send })}
      </p>{/if}
    {#if v?.online && v.error}<p class="bad" role="alert">
        {t('settings.library_host.one_failed')}{t('common.sep.colon')}{t(`error.${v.error.code}`)}
      </p>{/if}
    {#if v?.older}<div class="older">
        <p>{t('settings.library_host.older', { n: v.older })}</p>
        <Button {busy} onclick={() => sync(true)}>
          {t('settings.library_host.send_older', { n: v.older })}
        </Button>
      </div>{/if}
  {:else}<Pair job="library" known={hosts} onpaired={load} />{/if}
</Row>
{#if host}
  <Row id="download_how" stack>
    <Choice
      label={label('download_how')}
      value={host.download}
      options={(['all', 'on_demand'] as LibraryDownload[]).map((x) => ({
        value: x,
        label: t(`settings.library_host.${x}`),
        hint: t(`settings.library_host.${x}_h`),
        tag:
          x === 'all' && v?.missing_bytes
            ? t('settings.library_host.need', { size: bytes(v.missing_bytes) })
            : undefined,
      }))}
      onchange={(download) => store.save({ library_host: { download } })}
    />
    {#if tight}<p class="bad" role="alert">
        {t('settings.models.no_space', { need: bytes(v!.missing_bytes), free: bytes(free) })}
      </p>{/if}
  </Row>
  {#if host.download === 'on_demand'}<Row id="keep_gb">
      {#if v}<small class="num">
          {t('settings.library_host.used', { size: bytes(v.used_bytes) })}
        </small>{/if}<Pick
        label={label('keep_gb')}
        value={String(keep ?? '')}
        options={[
          ...sizes.map((n) => ({ value: String(n), label: `${n} GB` })),
          { value: '', label: t('settings.library_host.no_limit') },
        ]}
        onchange={(x) => store.save({ library_host: { keep_gb: x ? Number(x) : null } })}
      />
    </Row>{/if}
{/if}
<Confirm
  bind:open={ask}
  title={t('settings.compute.gone_ask', { name: host?.name ?? '' })}
  hint={t('settings.library_host.gone_hint')}
  action={t('settings.compute.disconnect')}
  onyes={leave}
/>

<style>
  .host {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px 24px;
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
  }
  p {
    font-size: var(--t-sm);
  }
  .now,
  .host + p,
  .older {
    margin-top: 14px;
  }
  .now {
    display: grid;
    gap: 8px;
  }
  i {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  i::after {
    content: '';
    display: block;
    height: 100%;
    background: var(--accent);
    transform: scaleX(var(--p));
    transform-origin: 0;
    transition: transform 0.6s linear;
  }
  .older {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 24px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }
</style>
