<script lang="ts">
  import { Copy, Download } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { api, get, type HttpsMode } from '@/lib/api';
  import { t, type Key } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Friends from '@/lib/link/Friends.svelte';
  import Renew from '../room/Renew.svelte';
  import Choice from './Choice.svelte';
  import { copy } from './copy';
  import Ice from './Ice.svelte';
  import OwnAddress from './OwnAddress.svelte';
  import PinSheet from './PinSheet.svelte';
  import Qr from './Qr.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';

  type Platform = 'ios' | 'android' | 'windows' | 'macos' | 'linux';
  type Tls = {
    mode: HttpsMode;
    active: boolean;
    secure_urls: string[];
    ca_url: string | null;
    instructions: { platform: Platform; steps: string[] }[];
    error: string | null;
    tailscale_name: string | null;
    connected_securely: boolean;
  };
  const n = $derived(store.s!.network),
    urls = $derived(
      [...(session.info?.secure_urls ?? []), ...(session.info?.urls ?? [])].filter(
        (u) => !u.includes('//localhost'),
      ),
    );
  let tls = $state.raw<Tls | null>(null),
    pick = $state(''),
    ask = $state(false),
    custom = $state(false),
    cert = $state(''),
    key = $state(''),
    code = $state<string | null>(null),
    os = $state<Platform>('ios');
  const url = $derived(
      urls.includes(pick)
        ? pick
        : (session.info?.urls.find((u) => !u.includes('//localhost')) ?? urls[0] ?? ''),
    ),
    mode = $derived<HttpsMode>(custom ? 'custom' : n.https),
    steps = $derived(t(`settings.net.steps.${os}`).split('\n'));
  /** Known causes are translated; others show the system message as is. */
  const why = (e: string) => {
    const k = `settings.net.errs.${e}`,
      s = t(k as Key);
    return s === k ? e : s;
  };
  const readTls = () =>
    get<Tls>('/tls').then(
      (r) => {
        tls = r;
      },
      () => {
        tls = null;
      },
    );
  onMount(() => {
    cert = n.cert_path ?? '';
    key = n.key_path ?? '';
    readTls();
  });
  // While in the local room, use the room state directly so it updates when someone else changes
  // the room code; while in an online room, query it separately.
  const here = $derived(room.room?.is_local ? room.room.code : null);
  $effect(() => {
    if (!here)
      api.room('local').then(
        (r) => {
          code = r.code;
        },
        () => {},
      );
  });
  // The port reopens only about 0.3 seconds after the server responds.
  const later = () =>
    setTimeout(() => {
      readTls();
      session.load();
    }, 1200);
  async function lan(on: boolean) {
    if (on && (!session.me?.profile.has_pin || session.me.pin_weak)) {
      ask = true;
      return;
    }
    if (
      await store.save(
        { network: { lan: on } },
        { undo: on ? undefined : t('settings.net.lan_off') },
      )
    )
      later();
  }
  async function https(v: HttpsMode) {
    custom = v === 'custom';
    if (custom && n.https !== 'custom') return;
    if (await store.save({ network: { https: v } })) later();
  }
  async function useCert() {
    if (
      await store.save(
        { network: { https: 'custom', cert_path: cert.trim(), key_path: key.trim() } },
        { errors: { invalid_input: t('settings.path_invalid') } },
      )
    ) {
      custom = false;
      later();
    }
  }
  const port = (v: string) =>
    /^\d+$/.test(v) && Number(v) >= 1 && Number(v) <= 65535 ? null : t('settings.net.port_bad');
  async function setPort(k: 'port' | 'https_port', v: string) {
    const ok = await store.save(
      { network: { [k]: Number(v) } },
      { errors: { conflict: t('settings.port_used') } },
    );
    if (ok) toast(t('settings.net.port_done', { port: v }));
    return ok;
  }
</script>

<h3>{t('settings.net.phone_title')}</h3>
{#key `${n.lan}${ask}`}<Switch id="lan" checked={n.lan} onchange={lan} />{/key}
<Row id="urls" stack>
  {#if urls.length}
    <div class="join">
      <Qr text={url} size={176} />
      <ul>
        {#each urls as u (u)}<li>
            <label class={{ on: u === url }}>
              <input
                class="sr"
                type="radio"
                name="url"
                checked={u === url}
                onchange={() => (pick = u)}
              /><span class="cut num">{u}</span>
            </label><IconButton
              label="{t('settings.copy')}{t('common.sep.colon')}{u}"
              onclick={() => copy(u)}
            >
              <Copy size={18} />
            </IconButton>
          </li>{/each}
      </ul>
    </div>
  {:else}<p class="dim">{t('settings.net.lan_off')}</p>{/if}
</Row>

<Row id="room_code">
  {#if here ?? code}<b class="num code">{here ?? code}</b>{/if}<Renew
    code="local"
    ondone={(c) => (code = c)}
  />
</Row>

<h3>{t('settings.net.https_title')}</h3>
<Row id="https" stack note={tls?.error ? t('settings.net.err', { e: why(tls.error) }) : null}>
  <Choice
    label={label('https')}
    value={mode}
    options={(['off', 'fixed', 'self_signed', 'tailscale', 'custom'] as HttpsMode[]).map((v) => ({
      value: v,
      label: t(`settings.net.${v}.l`),
      hint: t(`settings.net.${v}.h`),
      tag: tls?.active && v === n.https && v !== 'off' ? t('settings.net.active') : undefined,
    }))}
    onchange={https}
  />
  {#if mode === 'custom'}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        useCert();
      }}
    >
      <Field
        label={t('settings.net.cert')}
        placeholder={t('settings.net.cert_ph')}
        spellcheck="false"
        bind:value={cert}
      /><Field
        label={t('settings.net.key')}
        placeholder={t('settings.net.key_ph')}
        spellcheck="false"
        bind:value={key}
      />
      {#if cert.trim() !== (n.cert_path ?? '') || key.trim() !== (n.key_path ?? '') || n.https !== 'custom'}<div>
          <Button variant="primary" type="submit" disabled={!cert.trim() || !key.trim()}>
            {t('settings.apply')}
          </Button>
        </div>{/if}
    </form>
  {:else if mode === 'tailscale'}<p class="more">
      {tls?.tailscale_name
        ? t('settings.net.ts_name', { name: tls.tailscale_name })
        : t('settings.net.ts_none')}
    </p>
  {:else if (mode === 'self_signed' || mode === 'fixed') && tls?.ca_url}
    {const ca = $derived(
      (session.info?.urls.find((u) => !u.includes('//localhost')) ?? location.origin) + tls.ca_url,
    )}
    <div class="cert">
      <h4>{t('settings.net.install')}</h4>
      <Segmented
        label={t('settings.net.install')}
        bind:value={os}
        options={tls.instructions.map((i) => ({
          value: i.platform,
          label: t(`settings.net.${i.platform}`),
        }))}
      />
      <div class="how">
        <ol>
          {#each steps as s (s)}<li>{s}</li>{/each}
        </ol>
        {#if os === 'ios' || os === 'android'}<div class="q">
            <Qr text={ca} size={140} /><small>{t('settings.net.ca_qr')}</small>
          </div>{/if}
      </div>
      <a class="dl" href={tls.ca_url} download="karaoke-ca.crt">
        <Download size={18} />{t('settings.net.ca')}
      </a>
    </div>
  {/if}
</Row>

<h3>{t('settings.net.outside_title')}</h3>
<div class="row"><Friends quiet /></div>
<TextRow
  id="public_url"
  value={n.public_url ?? ''}
  placeholder={t('settings.net.public_ph')}
  inputmode="url"
  check={(v) => (v && !/^https?:\/\/[^\s/]+/.test(v) ? t('error.invalid_input') : null)}
  onsave={(v) => store.save({ network: { public_url: v || null } })}
/>
<OwnAddress />

<Ice />

<h3>{t('settings.net.port_title')}</h3>
<TextRow
  id="port"
  value={String(n.port)}
  confirm
  inputmode="numeric"
  check={port}
  onsave={(v) => setPort('port', v)}
/>
<TextRow
  id="https_port"
  value={String(n.https_port)}
  confirm
  inputmode="numeric"
  check={(v) => port(v) ?? (Number(v) === n.port ? t('settings.items.https_port.h') : null)}
  onsave={(v) => setPort('https_port', v)}
/>
<PinSheet
  bind:open={ask}
  title={t('settings.net.need_pin')}
  hint={t('settings.net.need_pin_hint')}
  ondone={() => lan(true)}
/>

<style>
  .code {
    font-size: var(--t-lg);
  }
  .join {
    display: flex;
    flex-wrap: wrap;
    gap: 28px;
    align-items: flex-start;
  }
  .join ul {
    flex: 1 1 260px;
  }
  li {
    display: flex;
    align-items: center;
  }
  label {
    flex: 1;
    min-height: var(--ctl);
    display: grid;
    align-items: center;
    padding: 0 14px;
    border-radius: 12px;
    cursor: pointer;
    color: var(--ink-2);
  }
  label:hover {
    background: var(--fill);
  }
  .on {
    color: var(--ink);
    font-weight: 700;
    background: var(--fill);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
  }
  form {
    display: grid;
    gap: 16px;
    margin-top: 16px;
    max-width: 560px;
  }
  .more {
    margin-top: 12px;
    max-width: 60ch;
  }
  .cert {
    margin-top: 24px;
    display: grid;
    gap: 14px;
    justify-items: start;
  }
  h4 {
    font-size: var(--t);
  }
  .how {
    display: flex;
    flex-wrap: wrap;
    gap: 24px 40px;
  }
  ol {
    list-style: decimal;
    padding-left: 1.4em;
    display: grid;
    gap: 8px;
    align-content: start;
  }
  ol li {
    display: list-item;
  }
  .how ol {
    flex: 1 1 300px;
  }
  .q {
    display: grid;
    gap: 8px;
  }
  .q small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    max-width: 16em;
  }
  .dl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    padding: 0 18px;
    border-radius: 99px;
    background: var(--fill-2);
    font-weight: 700;
  }
  .dl:hover {
    background: var(--fill-3);
  }
  .row {
    padding: 6px 0 20px;
  }
</style>
