<script lang="ts">
  import { Copy, Trash2 } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { api, compute, type ComputeClient, type ComputeShare, type Playlist } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { ago } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Compute from './Compute.svelte';
  import Confirm from './Confirm.svelte';
  import { copy } from './copy';
  import LibraryHost from './LibraryHost.svelte';
  import Row from './Row.svelte';
  import { errorText } from './store.svelte';
  import Switch from './Switch.svelte';
  /**
   * Splitting work across computers. This computer's work can stay here or go to another, and it
   * can also work for others. Each computer decides for itself, with any number of them.
   */
  let s = $state.raw<ComputeShare | null>(null),
    error = $state<string | null>(null),
    lists = $state.raw<Playlist[]>([]),
    busy = $state(false),
    saving = 0,
    ask = $state(false),
    who = $state.raw<ComputeClient | null>(null),
    now = $state(Date.now());
  const left = $derived(s?.code && s.code_expires_at ? Math.max(0, s.code_expires_at - now) : 0),
    mins = $derived(Math.ceil(left / 60_000));
  async function load() {
    try {
      const r = await compute.share();
      if (!saving) s = r;
      error = null;
    } catch (e) {
      error = errorText(e);
    }
  }
  /** Update the screen first, and revert on failure. */
  async function save(p: Parameters<typeof compute.patchShare>[0]) {
    const old = s!;
    s = { ...old, ...p };
    saving++;
    try {
      const r = await compute.patchShare(p);
      if (saving === 1) s = r;
    } catch (e) {
      s = old;
      toast(t('settings.save_failed', { e: errorText(e) }), 'bad');
    }
    saving--;
  }
  async function code() {
    busy = true;
    try {
      s = await compute.newCode();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    busy = false;
  }
  async function revoke(c: ComputeClient) {
    try {
      s = await compute.revoke(c.id);
      toast(t('settings.share.revoked', { name: c.name }));
    } catch (e) {
      toast(errorText(e), 'bad');
      load();
    }
  }
  onMount(() => {
    load();
    api.playlists().then(
      (l) => (lists = l),
      () => {},
    );
    const tick = setInterval(() => {
        now = Date.now();
      }, 1000),
      poll = setInterval(() => {
        if (s?.enabled && !document.hidden) load();
      }, 5000);
    return () => {
      clearInterval(tick);
      clearInterval(poll);
    };
  });
</script>

<h3>{t('settings.share.mine')}</h3>
<LibraryHost />
<Compute />

<h3>{t('settings.share.open')}</h3>
{#if error && !s}<Empty title={t('settings.load_failed')} hint={error}>
    <Button onclick={load}>{t('common.retry')}</Button>
  </Empty>
{:else if !s}<p class="dim">{t('common.loading')}</p>
{:else}
  {#key s.enabled}<Switch
      id="share_on"
      checked={s.enabled}
      onchange={(v) => save({ enabled: v })}
    />{/key}
  {#if s.enabled}
    <Switch id="share_library" checked={s.library} onchange={(v) => save({ library: v })} />
    <Switch id="share_process" checked={s.process} onchange={(v) => save({ process: v })} />
    <Row id="share_code" stack>
      {#if s.urls.length}<ul class="urls">
          {#each s.urls as u (u)}<li>
              <span class="cut num">{u}</span><IconButton
                label="{t('settings.copy')}{t('common.sep.colon')}{u}"
                onclick={() => copy(u)}
              >
                <Copy size={18} />
              </IconButton>
            </li>{/each}
        </ul>{:else}<p class="warn">{t('settings.share.no_url')}</p>
        <Button href="/settings/network?f=lan">{t('settings.section.network')}</Button>{/if}
      <div class="code">
        {#if left}<output class="num" aria-label={t('settings.compute.code')}>
            {s.code!.slice(0, 3)}
            {s.code!.slice(3)}
          </output><small class="num">{t('settings.share.expires', { n: mins })}</small>{/if}<Button
          variant={left ? 'ghost' : 'primary'}
          {busy}
          onclick={code}
        >
          {left ? t('settings.share.again') : t('settings.share.make')}
        </Button>
      </div>
    </Row>
    <Row id="share_clients" stack>
      {#if s.clients.length}<ul>
          {#each s.clients as c (c.id)}<li>
              <span class="who">
                <b class="cut">{c.name}</b><small>
                  {c.last_seen_at
                    ? t('settings.users.seen', {
                        t:
                          now - c.last_seen_at < 90_000
                            ? t('settings.users.now')
                            : ago(c.last_seen_at),
                      })
                    : t('settings.users.never')}
                </small>
              </span><IconButton
                label="{t('settings.share.revoke')}{t('common.sep.colon')}{c.name}"
                onclick={() => {
                  who = c;
                  ask = true;
                }}
              >
                <Trash2 size={20} />
              </IconButton>
            </li>{/each}
        </ul>{:else}<p class="dim">{t('settings.share.no_clients')}</p>{/if}
    </Row>
    {#if !s.library}<Row id="share_lists" stack>
        {#if lists.length}<ul>
            {#each lists as l (l.id)}<li>
                <label>
                  <input
                    type="checkbox"
                    checked={s.playlists.includes(l.id)}
                    onchange={(e) =>
                      save({
                        playlists: e.currentTarget.checked
                          ? [...s!.playlists, l.id]
                          : s!.playlists.filter((x) => x !== l.id),
                      })}
                  /><span class="cut">{l.name}</span><small class="num">
                    {t('settings.party.songs', { n: l.count })}
                  </small>
                </label>
              </li>{/each}
          </ul>{:else}<p class="dim">{t('settings.share.no_lists')}</p>{/if}
      </Row>
      {#if s.process}<Switch
          id="share_keep"
          checked={s.keep}
          onchange={(v) => save({ keep: v })}
        />{/if}{/if}
  {/if}
{/if}
<Confirm
  bind:open={ask}
  title={t('settings.share.revoke_ask', { name: who?.name ?? '' })}
  hint={t('settings.share.revoke_hint')}
  action={t('settings.share.revoke')}
  onyes={() => who && revoke(who)}
/>

<style>
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    min-height: 48px;
    border-top: 1px solid var(--line);
  }
  li label {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    min-height: 48px;
    cursor: pointer;
  }
  input {
    width: 22px;
    height: 22px;
    margin: 0;
    accent-color: var(--accent);
  }
  .who {
    padding: 8px 0;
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
  p {
    font-size: var(--t-sm);
  }
  .warn {
    color: var(--warn);
    margin-bottom: 10px;
  }
  .code {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 20px;
    margin-top: 16px;
  }
  output {
    font-size: calc(40px * var(--scale));
    font-weight: 900;
    line-height: 1.1;
  }
</style>
