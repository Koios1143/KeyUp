<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { type ApiToken, type TokenScope, upkeep } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { ago } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Choice from './Choice.svelte';
  import Confirm from './Confirm.svelte';
  import { copy } from './copy';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { errorText } from './store.svelte';

  /**
   * API tokens of the current account. `on` is whether the public API is enabled: when off, none
   * can be added but they can still be revoked.
   */
  let { on }: { on: boolean } = $props();
  const DAYS = ['30', '90', '365', '0'] as const;
  let list = $state.raw<ApiToken[] | null>(null),
    failed = $state<string | null>(null),
    open = $state(false),
    name = $state(''),
    scope = $state<TokenScope>('read'),
    days = $state<(typeof DAYS)[number]>('90'),
    busy = $state(false),
    error = $state<string | null>(null),
    made = $state<string | null>(null),
    gone = $state.raw<ApiToken | null>(null),
    ask = $state(false);
  async function load() {
    failed = null;
    try {
      list = await upkeep.tokens();
    } catch (e) {
      failed = errorText(e);
    }
  }
  onMount(load);
  function start() {
    name = '';
    scope = 'read';
    days = '90';
    error = made = null;
    open = true;
  }
  async function create(e?: SubmitEvent) {
    e?.preventDefault();
    if (!name.trim() || busy) return;
    busy = true;
    error = null;
    try {
      const { token, ...info } = await upkeep.createToken({
        name: name.trim(),
        scope,
        ...(days === '0' ? {} : { expires_days: Number(days) }),
      });
      list = [info, ...(list ?? [])];
      made = token;
    } catch (x) {
      error = errorText(x, { conflict: t('settings.api.too_many') });
    }
    busy = false;
  }
  async function revoke(x: ApiToken) {
    try {
      await upkeep.deleteToken(x.id);
      list = list!.filter((y) => y.id !== x.id);
      toast(t('settings.api.revoked', { name: x.name }));
    } catch (e) {
      toast(errorText(e), 'bad');
      void load();
    }
  }
  const facts = (x: ApiToken) =>
    [
      t(`settings.api.${x.scope}.l`),
      x.last_used_at
        ? t('settings.api.used', { t: ago(x.last_used_at) })
        : t('settings.api.unused'),
      !x.expires_at
        ? t('settings.api.no_end')
        : x.expires_at < Date.now()
          ? t('settings.api.ended')
          : t('settings.api.until', { date: new Date(x.expires_at).toLocaleDateString(lang()) }),
    ].join(t('common.sep.comma'));
  // Do not keep the token value after closing.
  $effect(() => {
    if (!open) made = null;
  });
</script>

<Row id="tokens" stack>
  {#if failed}<p class="line">{failed}<Button onclick={load}>{t('common.retry')}</Button></p>
  {:else if !list}<p class="dim">{t('common.loading')}</p>
  {:else}
    {#if list.length}<ul>
        {#each list as x (x.id)}<li>
            <div>
              <b class="cut">{x.name}</b><small
                class={{ end: !!x.expires_at && x.expires_at < Date.now() }}
              >
                {facts(x)}
              </small>
            </div>
            <Button
              variant="ghost"
              aria-label="{t('settings.api.revoke')}{t('common.sep.colon')}{x.name}"
              onclick={() => {
                gone = x;
                ask = true;
              }}
            >
              {t('settings.api.revoke')}
            </Button>
          </li>{/each}
      </ul>{/if}
    {#if on}<Button onclick={start}><Plus size={18} />{t('settings.api.new')}</Button>{:else}<p
        class="dim"
      >
        {t('settings.api.off')}
      </p>{/if}
  {/if}
</Row>

<Sheet bind:open title={made ? t('settings.api.made') : t('settings.api.new')} center>
  {#if made}
    <p>{t('settings.api.once')}</p>
    <code>{made}</code>
  {:else}
    <form
      id="new-token"
      onsubmit={create}
      {@attach (f: HTMLFormElement) => f.querySelector('input')?.focus()}
    >
      <Field
        label={t('settings.api.name')}
        hint={t('settings.api.name_hint')}
        bind:value={name}
        maxlength={60}
        autocomplete="off"
        {error}
      />
      <div>
        <h4>{t('settings.api.scope')}</h4>
        <Choice
          label={t('settings.api.scope')}
          value={scope}
          options={(['read', 'control'] as const).map((v) => ({
            value: v,
            label: t(`settings.api.${v}.l`),
            hint: t(`settings.api.${v}.h`),
          }))}
          onchange={(v) => (scope = v)}
        />
      </div>
      <div class="end">
        <h4>{t('settings.api.expires')}</h4>
        <Pick
          label={t('settings.api.expires')}
          value={days}
          options={DAYS.map((v) => ({
            value: v,
            label: v === '0' ? t('settings.api.no_end') : t('settings.api.days', { n: v }),
          }))}
          onchange={(v) => (days = v)}
        />
      </div>
    </form>
  {/if}
  {#snippet footer()}
    {#if made}<Button variant="ghost" onclick={() => (open = false)}>
        {t('common.close')}
      </Button><Button variant="primary" onclick={() => copy(made!)}>{t('settings.copy')}</Button>
    {:else}<Button variant="ghost" onclick={() => (open = false)}>
        {t('common.cancel')}
      </Button><Button
        variant="primary"
        type="submit"
        form="new-token"
        disabled={!name.trim()}
        {busy}
      >
        {t('settings.api.create')}
      </Button>{/if}
  {/snippet}
</Sheet>
<Confirm
  bind:open={ask}
  title={t('settings.api.revoke_ask', { name: gone?.name ?? '' })}
  hint={t('settings.api.revoke_hint')}
  action={t('settings.api.revoke')}
  onyes={() => gone && revoke(gone)}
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
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 16px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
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
  .end {
    color: var(--warn);
  }
  form {
    display: grid;
    gap: 18px;
  }
  h4 {
    font-size: inherit;
    font-weight: 700;
    margin-bottom: 4px;
  }
  div.end {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    color: inherit;
  }
  div.end h4 {
    margin: 0;
  }
  code {
    display: block;
    margin-top: 14px;
    padding: 16px;
    border-radius: 12px;
    background: var(--fill);
    font:
      500 var(--t-sm)/1.6 Consolas,
      ui-monospace,
      monospace;
    overflow-wrap: anywhere;
    user-select: all;
  }
</style>
