<script lang="ts">
  import { Pencil, Trash2 } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import { approve } from '@/app/account.svelte';
  import { api, del, patch, type Profile, type Role } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { ago } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { PIN_MIN, pinOk } from '@/lib/ui/pin';
  import Confirm from './Confirm.svelte';
  import Pick from './Pick.svelte';
  import PinSheet from './PinSheet.svelte';
  import { limitFrom, limitOptions, limitValue } from './queueLimit';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { errorText, store } from './store.svelte';
  import Switch from './Switch.svelte';

  let people = $state.raw<Profile[] | null>(null),
    failed = $state(false),
    pin = $state(false),
    theirs = $state(false),
    who = $state<Profile | null>(null),
    act = $state<'delete' | 'pin' | 'refuse'>('delete'),
    ask = $state(false),
    name = $state(''),
    code = $state(''),
    error = $state<string | null>(null),
    busy = $state(false);
  const f = $derived(store.s!.features),
    d = $derived(store.s!.party.singer_defaults),
    rule = $derived(store.s!.party.max_per_person),
    me = $derived(session.me!.profile),
    owners = $derived(people?.filter((p) => p.role === 'owner').length ?? 0);
  async function load() {
    failed = false;
    try {
      people = await api.profiles();
    } catch {
      failed = true;
    }
  }
  onMount(load);
  const KEY = { delete: 'delete', pin: 'reset', refuse: 'refuse' } as const;
  const swap = (p: Profile) => {
    people = people!.map((x) => (x.id === p.id ? p : x));
  };
  async function role(p: Profile, r: Role) {
    try {
      swap(await patch<Profile>(`/profiles/${p.id}`, { role: r }));
      toast(
        t('settings.users.role_done', { name: p.name, role: t(`settings.users.${r}`) }),
        'info',
        { label: t('settings.undo'), run: () => void role(p, p.role) },
      );
    } catch (e) {
      people = [...people!];
      toast(errorText(e, { invalid_input: t('settings.users.need_pin') }), 'bad');
    }
  }
  /** Update the screen first, then revert on failure. */
  async function limit(p: Profile, v: string) {
    const queue_limit = limitFrom(v),
      old = limitValue(p),
      now: Profile = { ...p, queue_limit: queue_limit ?? undefined };
    swap(now);
    try {
      swap(await patch<Profile>(`/profiles/${p.id}`, { queue_limit }));
      toast(
        t('settings.users.limit_done', {
          name: p.name,
          v: limitOptions(rule, v).find((o) => o.value === v)!.label,
        }),
        'info',
        { label: t('settings.undo'), run: () => void limit(now, old) },
      );
    } catch (e) {
      swap(p);
      toast(errorText(e), 'bad');
    }
  }
  let naming = $state(false),
    called = $state(''),
    bad = $state<string | null>(null);
  async function rename(e: SubmitEvent) {
    e.preventDefault();
    const p = who!,
      name = called.trim();
    if (!name || busy) return;
    if (name === p.name) {
      naming = false;
      return;
    }
    busy = true;
    bad = null;
    try {
      swap(await patch<Profile>(`/profiles/${p.id}`, { name }));
      naming = false;
      toast(t('settings.users.renamed', { name }));
    } catch (x) {
      bad = errorText(x, { conflict: t('settings.users.name_used') });
    }
    busy = false;
  }
  async function yes() {
    const p = who!;
    try {
      if (act !== 'pin') {
        await del(`/profiles/${p.id}`);
        people = people!.filter((x) => x.id !== p.id);
        toast(
          t(act === 'refuse' ? 'settings.users.refused' : 'settings.users.deleted', {
            name: p.name,
          }),
        );
      } else {
        swap(await patch<Profile>(`/profiles/${p.id}`, { reset_pin: true }));
        toast(t('settings.users.reset_done', { name: p.name }));
      }
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  async function ok(p: Profile) {
    const x = await approve(p);
    if (x) swap(x);
  }
  // Someone signs up while this page is open: reload when a new waiting person appears in the room.
  const waiting = $derived(
    (room.room?.members ?? [])
      .filter((m) => m.profile?.pending)
      .map((m) => m.profile!.id)
      .join(),
  );
  $effect(() => {
    if (
      waiting &&
      untrack(() => people && waiting.split(',').some((x) => !people!.some((p) => p.id === x)))
    )
      void load();
  });
  async function add() {
    if (!name.trim() || busy) return;
    if (code && !pinOk(code)) {
      error = t('profile.login.pin_bad', { n: PIN_MIN });
      return;
    }
    busy = true;
    error = null;
    try {
      const r = await api.createProfile({ name: name.trim(), pin: code || undefined });
      people = [...people!, r.me.profile];
      toast(t('settings.users.added', { name: r.me.profile.name }));
      name = code = '';
    } catch (e) {
      error = errorText(e, { conflict: t('settings.users.name_used') });
    }
    busy = false;
  }
</script>

<Row id="my_pin">
  <span class="dim">
    {me.has_pin ? t('settings.users.has_pin') : t('settings.users.no_pin')}
  </span><Button onclick={() => (pin = true)}>
    {me.has_pin ? t('settings.users.pin_change') : t('settings.users.pin_set')}
  </Button>
</Row>
<Switch
  id="f_accounts"
  checked={f.accounts}
  onchange={(v) => store.save({ features: { accounts: v } })}
/>
<Switch
  id="f_approve_accounts"
  checked={f.approve_accounts}
  disabled={!f.accounts}
  onchange={(v) => store.save({ features: { approve_accounts: v } })}
/>
<Switch
  id="f_guests"
  checked={f.guests}
  onchange={(v) => store.save({ features: { guests: v } })}
/>
<Row id="users" stack>
  {#if failed}<p>
      {t('settings.users.failed')}
      <Button onclick={load}>{t('common.retry')}</Button>
    </p>
  {:else if people}<ul>
      {#each people.filter((p) => p.pending) as p (p.id)}
        <li>
          <Avatar profile={p} size={44} />
          <div class="who">
            <b class="cut">{p.name}</b><small class="wait">
              {t('settings.users.waiting')}
            </small><small>{t('settings.users.waiting_hint')}</small>
          </div>
          <div class="do">
            <Button variant="primary" onclick={() => ok(p)}>
              {t('settings.users.approve')}
            </Button><Button
              variant="ghost"
              onclick={() => {
                who = p;
                act = 'refuse';
                ask = true;
              }}
            >
              {t('settings.users.refuse')}
            </Button>
          </div>
        </li>
      {/each}
      {#each people.filter((p) => p.role !== 'guest') as p (p.id)}{const mine = $derived(
          p.id === me.id,
        )}
        <li>
          <Avatar profile={p} size={44} />
          <div class="who">
            <b class="cut">
              {p.name}{#if mine}<small>{t('settings.users.you')}</small>{/if}
            </b><small>
              {p.has_pin ? t('settings.users.has_pin') : t('settings.users.no_pin')}{t(
                'common.sep.comma',
              )}{p.last_seen_at
                ? t('settings.users.seen', {
                    t:
                      Date.now() - p.last_seen_at < 90_000
                        ? t('settings.users.now')
                        : ago(p.last_seen_at),
                  })
                : t('settings.users.never')}
            </small>
          </div>
          {#if !mine}<span class="ren">
              <IconButton
                label="{t('settings.users.rename')}{t('common.sep.colon')}{p.name}"
                onclick={() => {
                  who = p;
                  called = p.name;
                  bad = null;
                  naming = true;
                }}
              >
                <Pencil size={20} />
              </IconButton>
            </span>{/if}
          <div class="do">
            {#if mine}<span class="dim me">{t(`settings.users.${p.role}`)}</span>{:else}
              {#key people}<Pick
                  label="{t('settings.users.role')}{t('common.sep.colon')}{p.name}"
                  value={p.role}
                  options={[
                    { value: 'member' as Role, label: t('settings.users.member') },
                    {
                      value: 'owner' as Role,
                      label: t('settings.users.owner'),
                      disabled: !p.has_pin,
                    },
                  ]}
                  onchange={(r) => role(p, r)}
                />{/key}
              {#if p.role === 'member' && !p.has_pin}<Button
                  variant="ghost"
                  onclick={() => {
                    who = p;
                    theirs = true;
                  }}
                >
                  {t('settings.users.pin_set')}
                </Button>{:else if p.role === 'member'}<Button
                  variant="ghost"
                  onclick={() => {
                    who = p;
                    act = 'pin';
                    ask = true;
                  }}
                >
                  {t('settings.users.reset_pin')}
                </Button>{/if}
              <IconButton
                label="{t('common.delete')}{t('common.sep.colon')}{p.name}"
                disabled={p.role === 'owner' && owners < 2}
                onclick={() => {
                  who = p;
                  act = 'delete';
                  ask = true;
                }}
              >
                <Trash2 size={20} />
              </IconButton>{/if}
          </div>
          {#if p.role === 'member'}{const v = $derived(limitValue(p))}
            <div class="lim">
              <span aria-hidden="true">{t('settings.users.limit')}</span><Pick
                label="{t('settings.users.limit')}{t('common.sep.colon')}{p.name}"
                value={v}
                options={limitOptions(rule, v)}
                onchange={(x) => limit(p, x)}
              />
            </div>{/if}
        </li>
      {/each}
    </ul>
  {:else}<p class="dim">{t('common.loading')}</p>{/if}
</Row>
<Row id="add_user" stack>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      add();
    }}
  >
    <Field
      label={t('settings.users.name')}
      maxlength={24}
      autocomplete="off"
      {error}
      bind:value={name}
    /><Field
      label={t('settings.users.pin_opt')}
      type="password"
      inputmode="numeric"
      autocomplete="new-password"
      maxlength={32}
      hint={t('settings.users.pin_hint', { n: PIN_MIN })}
      bind:value={code}
    /><Button type="submit" {busy} disabled={!name.trim()}>{t('settings.users.add')}</Button>
  </form>
</Row>
<h3>{t('settings.users.defaults')}</h3>
<p class="dim def">{t('settings.users.defaults_h')}</p>
<Row id="def_guide">
  <div class="s">
    <Slider
      label={label('def_guide')}
      hideLabel
      min={0}
      max={1}
      step={0.05}
      value={d.guide_level}
      format={(v) => t('settings.look.percent', { n: Math.round(v * 100) })}
      onchange={(v) => store.save({ party: { singer_defaults: { guide_level: v } } })}
    />
  </div>
</Row>
<Switch
  id="def_fill"
  checked={d.fill_in}
  onchange={(v) => store.save({ party: { singer_defaults: { fill_in: v } } })}
/>
<Sheet bind:open={naming} title={t('settings.users.rename_title')} center>
  <form id="rename" class="one" onsubmit={rename}>
    <Field
      label={t('settings.users.name')}
      maxlength={24}
      autocomplete="off"
      error={bad}
      bind:value={called}
    />
  </form>
  {#snippet footer()}<Button variant="ghost" onclick={() => (naming = false)}>
      {t('common.cancel')}
    </Button><Button type="submit" form="rename" variant="primary" {busy} disabled={!called.trim()}>
      {t('common.save')}
    </Button>{/snippet}
</Sheet>
<PinSheet
  bind:open={pin}
  title={me.has_pin ? t('settings.users.pin_change') : t('settings.users.pin_set')}
  ondone={load}
/>
<PinSheet
  bind:open={theirs}
  title={t('settings.users.pin_for', { name: who?.name ?? '' })}
  hint={t('settings.users.pin_for_hint')}
  save={async (v) => {
    const p = who!;
    swap(await patch<Profile>(`/profiles/${p.id}`, { pin: v }));
    toast(t('settings.users.pin_for_done', { name: p.name }));
  }}
/>
<Confirm
  bind:open={ask}
  title={t(`settings.users.${KEY[act]}_ask`, { name: who?.name ?? '' })}
  hint={t(`settings.users.${KEY[act]}_hint`)}
  action={act === 'delete'
    ? t('common.delete')
    : t(act === 'pin' ? 'settings.users.reset_pin' : 'settings.users.refuse')}
  onyes={yes}
/>

<style>
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 8px 16px;
    padding: 10px 0;
  }
  .who b,
  .who > small {
    display: block;
  }
  b small {
    margin-left: 8px;
  }
  .wait {
    color: var(--warn);
  }
  small {
    font-weight: 500;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .do {
    grid-column: 4;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .me {
    padding-right: 12px;
  }
  .def {
    font-size: var(--t-sm);
  }
  .s {
    width: min(calc(300px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
  form.one {
    grid-template-columns: minmax(0, 1fr);
  }
  .lim {
    grid-column: 2 / -1;
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  form {
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 14px;
    align-items: start;
  }
  form > :global(button) {
    margin-top: 30px;
  }
  @media (max-width: 759px) {
    li {
      grid-template-columns: auto minmax(0, 1fr) auto;
    }
    .do {
      grid-column: 2 / -1;
      flex-wrap: wrap;
    }
    li:has(.me) .do {
      grid-column: 3;
    }
    form {
      grid-template-columns: minmax(0, 1fr);
    }
    form > :global(button) {
      margin: 0;
      justify-self: start;
    }
  }
</style>
