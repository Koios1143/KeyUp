<script lang="ts">
  import { ExternalLink, Plus } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import {
    api,
    ApiFail,
    type ConnectMusicServer,
    type ErrorCode,
    type MusicServer,
    type MusicServerKind,
    type PlexMachine,
    type PlexPin,
    upkeep,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { KINDS, servers } from '../import/servers.svelte';
  import Confirm from './Confirm.svelte';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { errorText } from './store.svelte';

  /** Jellyfin, Subsonic and Plex servers whose songs can be searched and imported. */
  const PORT: Record<MusicServerKind, number> = { jellyfin: 8096, subsonic: 4533, plex: 32400 };
  /** These are about the address, the other errors about the sign-in. */
  const PLACE: ErrorCode[] = [
    'music_server_offline',
    'music_server_kind',
    'music_server_certificate',
  ];
  let loaded = $state(false),
    failed = $state<string | null>(null),
    /** Result of the last test of each server */
    tested = $state.raw<Record<string, { ok: boolean; text: string }>>({}),
    testing = $state<string | null>(null),
    gone = $state.raw<MusicServer | null>(null),
    ask = $state(false),
    open = $state(false);
  let kind = $state<MusicServerKind>('jellyfin'),
    /** Password, or an API key; code from plex.tv, or a token */
    typed = $state<'account' | 'key'>('account'),
    how = $state<'code' | 'token'>('code'),
    url = $state(''),
    username = $state(''),
    password = $state(''),
    token = $state(''),
    name = $state(''),
    busy = $state(false),
    form = $state<HTMLFormElement>(),
    error = $state.raw<{ text: string; place: boolean } | null>(null),
    pin = $state.raw<PlexPin | null>(null),
    machines = $state.raw<PlexMachine[] | null>(null),
    machine = $state('');
  const code = $derived(kind === 'plex' && how === 'code'),
    secret = $derived(kind === 'plex' || (kind === 'jellyfin' && typed === 'key')),
    whole = $derived(
      code ? !!machine : !!url.trim() && (secret ? !!token.trim() : !!username.trim()),
    ),
    /** Shown at the password, key or token */
    refused = $derived(error && !error.place ? error.text : null);

  async function load() {
    failed = null;
    try {
      servers.set(await api.musicServers());
      loaded = true;
    } catch (e) {
      failed = errorText(e);
    }
  }
  onMount(load);
  function start() {
    kind = 'jellyfin';
    url = name = username = '';
    forget();
    open = true;
  }
  /** Nothing secret stays in the page once it is used or no longer needed. */
  function forget() {
    password = token = machine = '';
    pin = machines = error = null;
  }
  $effect(() => {
    if (!open) forget();
  });
  const fail = (e: unknown) => {
    error = { text: errorText(e), place: e instanceof ApiFail && PLACE.includes(e.code) };
  };
  async function connect() {
    if (busy || !whole) return;
    busy = true;
    error = null;
    const want: ConnectMusicServer = {
      kind,
      name: name.trim() || null,
      ...(code
        ? { pin: pin!.id, machine }
        : {
            url: url.trim(),
            ...(secret ? { token: token.trim() } : { username: username.trim(), password }),
          }),
    };
    try {
      const made = await upkeep.connectServer(want);
      servers.set([...servers.list.filter((s) => s.id !== made.id), made]);
      tested = {};
      open = false;
      toast(t('settings.servers.connected', { name: made.name }));
    } catch (e) {
      fail(e);
      // On phones the field may be below the edge.
      await tick();
      form?.querySelector<HTMLElement>('[aria-invalid=true]')?.focus();
    }
    busy = false;
  }
  async function getCode() {
    busy = true;
    error = machines = null;
    try {
      pin = await upkeep.plexCode();
    } catch (e) {
      fail(e);
    }
    busy = false;
  }
  /** Ask every three seconds whether the code has been entered. */
  $effect(() => {
    const p = pin;
    if (!p || machines || !open || !code) return;
    let stop = false,
      timer: ReturnType<typeof setTimeout>;
    const again = async () => {
      try {
        const r = await upkeep.plexSignIn(p.id);
        if (stop) return;
        if (r.machines) {
          machines = r.machines;
          machine = r.machines[0]?.id ?? '';
          return;
        }
      } catch (e) {
        if (stop) return;
        if (e instanceof ApiFail && e.code !== 'offline' && !e.retryable) {
          pin = null;
          if (e.code === 'not_found')
            error = { text: t('settings.servers.pin_gone'), place: false };
          else fail(e);
          return;
        }
      }
      timer = setTimeout(again, 3000);
    };
    timer = setTimeout(again, 3000);
    return () => {
      stop = true;
      clearTimeout(timer);
    };
  });
  async function check(s: MusicServer) {
    testing = s.id;
    try {
      await upkeep.checkServer(s.id);
      tested = { ...tested, [s.id]: { ok: true, text: t('settings.servers.ok') } };
    } catch (e) {
      tested = { ...tested, [s.id]: { ok: false, text: errorText(e) } };
    }
    testing = null;
  }
  async function remove(s: MusicServer) {
    try {
      await upkeep.removeServer(s.id);
      servers.set(servers.list.filter((x) => x.id !== s.id));
    } catch (e) {
      toast(errorText(e), 'bad');
      void load();
    }
  }
</script>

<Row id="music_servers" stack>
  {#if failed}<p class="line">{failed}<Button onclick={load}>{t('common.retry')}</Button></p>
  {:else if !loaded}<p class="dim">{t('common.loading')}</p>
  {:else}
    {#if servers.list.length}<ul>
        {#each servers.list as s (s.id)}{const r = $derived(tested[s.id])}
          <li>
            <div>
              <b>{s.name}</b><small>
                {[KINDS[s.kind], s.url, s.username].filter(Boolean).join(t('common.sep.comma'))}
              </small>{#if r}<small class={{ bad: !r.ok }} role="status">{r.text}</small>{/if}
            </div>
            <span>
              <Button
                variant="ghost"
                aria-label={t('settings.servers.remove_of', { name: s.name })}
                onclick={() => {
                  gone = s;
                  ask = true;
                }}
              >
                {t('settings.servers.remove')}
              </Button><Button
                busy={testing === s.id}
                disabled={!!testing}
                aria-label={t('settings.servers.check_of', { name: s.name })}
                onclick={() => check(s)}
              >
                {t('settings.servers.check')}
              </Button>
            </span>
          </li>{/each}
      </ul>{/if}
    <Button onclick={start}><Plus size={18} />{t('settings.servers.add')}</Button>
  {/if}
</Row>

<Sheet bind:open title={t('settings.servers.title')} center>
  <form
    bind:this={form}
    id="music-server"
    onsubmit={(e) => {
      e.preventDefault();
      void connect();
    }}
  >
    <div class="pick">
      <b>{t('settings.servers.kind')}</b>
      <Segmented
        label={t('settings.servers.kind')}
        bind:value={kind}
        options={(['jellyfin', 'subsonic', 'plex'] as const).map((v) => ({
          value: v,
          // Short, so that the three fit beside each other on a phone
          label: v === 'subsonic' ? 'Navidrome' : KINDS[v],
        }))}
        onchange={forget}
      />
    </div>
    {#if kind !== 'subsonic'}<div class="pick">
        <b>{t('settings.servers.how')}</b>
        {#if kind === 'plex'}<Segmented
            label={t('settings.servers.how')}
            bind:value={how}
            options={(['code', 'token'] as const).map((v) => ({
              value: v,
              label: t(`settings.servers.${v}`),
            }))}
            onchange={forget}
          />{:else}<Segmented
            label={t('settings.servers.how')}
            bind:value={typed}
            options={(['account', 'key'] as const).map((v) => ({
              value: v,
              label: t(`settings.servers.${v}`),
            }))}
            onchange={forget}
          />{/if}
      </div>{/if}
    {#if code}
      <div class="code" role="status">
        {#if machines}
          {#if machines.length}<div class="pick">
              <b>{t('settings.servers.pin_pick')}</b>
              <Pick
                label={t('settings.servers.pin_pick')}
                value={machine}
                options={machines.map((m) => ({
                  value: m.id,
                  label: m.owned ? m.name : t('settings.servers.shared', { name: m.name }),
                }))}
                onchange={(v) => (machine = v)}
              />
            </div>{:else}<p>{t('settings.servers.pin_none')}</p>{/if}
        {:else if pin}
          <p>{t('settings.servers.pin_how')}</p>
          <strong class="num">{pin.code}</strong>
          <Button href="https://plex.tv/link">
            <ExternalLink size={18} />{t('settings.servers.pin_open')}
          </Button>
          <p class="dim">{t('settings.servers.pin_wait')}</p>
        {:else}
          <p>{t('settings.servers.pin_h')}</p>
          <Button {busy} onclick={getCode}>{t('settings.servers.pin_get')}</Button>
        {/if}
      </div>
    {:else}
      <Field
        label={t('settings.servers.url')}
        hint={t('settings.servers.url_h', { url: `http://192.168.1.20:${PORT[kind]}` })}
        error={error?.place ? error.text : null}
        bind:value={url}
        inputmode="url"
        maxlength={500}
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
      />
      {#if secret}<Field
          label={t(`settings.servers.${kind === 'plex' ? 'token' : 'key'}`)}
          error={refused}
          bind:value={token}
          type="password"
          maxlength={500}
          autocomplete="off"
        />{:else}<Field
          label={t('settings.servers.user')}
          bind:value={username}
          maxlength={200}
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
        /><Field
          label={t('settings.servers.password')}
          hint={t('settings.servers.password_h')}
          error={refused}
          bind:value={password}
          type="password"
          maxlength={500}
          autocomplete="new-password"
        />{/if}
    {/if}
    {#if !code || machine}<Field
        label={t('settings.servers.name')}
        bind:value={name}
        maxlength={60}
        autocomplete="off"
      />{/if}
    {#if error && code}<p class="bad" role="alert">{error.text}</p>{/if}
  </form>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button
      variant="primary"
      type="submit"
      form="music-server"
      disabled={!whole}
      busy={busy && whole}
    >
      {t('settings.servers.connect')}
    </Button>{/snippet}
</Sheet>
<Confirm
  bind:open={ask}
  title={t('settings.servers.remove_ask', { name: gone?.name ?? '' })}
  hint={t('settings.servers.remove_h')}
  action={t('settings.servers.remove')}
  onyes={() => gone && remove(gone)}
/>

<style>
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }
  ul {
    margin-bottom: 14px;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  li > div {
    flex: 1 1 200px;
    min-width: 0;
  }
  li > span {
    display: flex;
    gap: 8px;
  }
  li b,
  small {
    display: block;
    overflow-wrap: anywhere;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  small.bad {
    color: var(--warn);
    max-width: 60ch;
  }
  form {
    display: grid;
    gap: 18px;
  }
  .pick,
  .code {
    display: grid;
    gap: 6px;
    justify-items: start;
  }
  .code {
    gap: 12px;
  }
  strong {
    font-size: 34px;
    font-weight: 700;
    letter-spacing: 0.12em;
    user-select: all;
  }
  p.bad {
    color: var(--bad);
  }
</style>
