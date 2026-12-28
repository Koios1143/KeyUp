<script lang="ts">
  import { ApiFail, compute, type ComputeJob, type ComputeStatus } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { hostUrl } from './hostUrl';
  import { errorText, store } from './store.svelte';
  /**
   * Connect another computer. `known` is a computer already paired and handling other work, which
   * can be reused directly.
   */
  let {
    job,
    known = [],
    onpaired,
  }: {
    job: ComputeJob;
    known?: { url: string; name: string }[];
    onpaired: (s: ComputeStatus) => void;
  } = $props();
  let url = $state(''),
    code = $state(''),
    urlError = $state<string | null>(null),
    codeError = $state<string | null>(null),
    knownError = $state<string | null>(null),
    busy = $state(false);
  const reason = (e: unknown) => {
    const c = e instanceof ApiFail ? e.code : 'internal';
    return c === 'offline'
      ? t('settings.compute.unreachable')
      : c === 'feature_disabled'
        ? t(`settings.compute.closed_${job}`)
        : c === 'conflict'
          ? t('settings.compute.loop')
          : c === 'invalid_input'
            ? t('settings.compute.itself')
            : errorText(e);
  };
  async function done(s: ComputeStatus) {
    url = '';
    code = '';
    await store.load();
    toast(t('settings.compute.paired', { name: s.name }));
    onpaired(s);
  }
  async function pair() {
    const u = hostUrl(url);
    urlError = 'error' in u ? t(`settings.compute.url_${u.error}`) : null;
    codeError = /^\d{6}$/.test(code.trim()) ? null : t('settings.compute.code_bad');
    if ('error' in u || codeError || busy) return;
    busy = true;
    try {
      await done(await compute.pair(u.url, code.trim(), [job]));
    } catch (e) {
      const c = e instanceof ApiFail ? e.code : 'internal';
      if (c === 'forbidden' || c === 'unauthorized') codeError = t('settings.compute.code_wrong');
      else urlError = reason(e);
    }
    busy = false;
  }
  async function reuse(url: string) {
    if (busy) return;
    busy = true;
    knownError = null;
    try {
      await done(await compute.pair(url, null, [job]));
    } catch (e) {
      knownError = reason(e);
    }
    busy = false;
  }
</script>

{#if known.length}<div class="known">
    {#each known as k (k.url)}<Button
        variant={known.length > 1 ? 'soft' : 'primary'}
        {busy}
        onclick={() => reuse(k.url)}
      >
        {t('settings.compute.same', { name: k.name || k.url })}
      </Button>{/each}{#if knownError}<p class="bad" role="alert">{knownError}</p>{/if}
  </div>
  <p class="dim or">{t('settings.compute.or')}</p>{/if}
<form
  onsubmit={(e) => {
    e.preventDefault();
    pair();
  }}
>
  <Field
    label={t('settings.compute.url')}
    placeholder={t('settings.compute.url_ph')}
    inputmode="url"
    autocapitalize="off"
    autocomplete="off"
    spellcheck="false"
    error={urlError}
    bind:value={url}
  /><Field
    label={t('settings.compute.code')}
    placeholder="000000"
    inputmode="numeric"
    maxlength={6}
    autocomplete="one-time-code"
    error={codeError}
    bind:value={code}
  /><Button
    type="submit"
    variant={known.length === 1 ? 'soft' : 'primary'}
    {busy}
    disabled={!url.trim() || !code.trim()}
  >
    {t('settings.compute.connect')}
  </Button>
</form>
<p class="dim">{t('settings.compute.where')}</p>

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 160px auto;
    gap: 14px;
    align-items: start;
  }
  form > :global(button) {
    margin-top: 30px;
  }
  p {
    font-size: var(--t-sm);
  }
  form + p {
    margin-top: 10px;
  }
  .known {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
  }
  .or {
    margin: 14px 0 6px;
  }
  .bad {
    color: var(--bad);
  }
  @media (max-width: 759px) {
    form {
      grid-template-columns: minmax(0, 1fr);
    }
    form > :global(button) {
      margin: 0;
    }
  }
</style>
