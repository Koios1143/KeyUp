<script lang="ts">
  import { Download, Upload } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { backup, type BackupCopy, type BackupMode, type BackupPreview } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { bytes } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Choice from './Choice.svelte';
  import Pick from './Pick.svelte';
  import { counts, lines, READ_ERRORS, RESTORE_ERRORS, suggest } from './restore';
  import Row from './Row.svelte';
  import { errorText, store } from './store.svelte';

  let copies = $state.raw<BackupCopy[] | null>(null),
    failed = $state<string | null>(null),
    file = $state<HTMLInputElement>(),
    form = $state<HTMLFormElement>(),
    reading = $state(false);
  const when = (ms: number) =>
    new Date(ms).toLocaleString(lang(), {
      year: 'numeric',
      month: 'numeric',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false,
    });
  async function load() {
    failed = null;
    try {
      copies = await backup.copies();
    } catch (e) {
      failed = errorText(e);
    }
  }
  onMount(load);
  function save() {
    const a = document.createElement('a');
    a.href = backup.url;
    a.download = '';
    document.body.append(a);
    a.click();
    a.remove();
  }

  let open = $state(false),
    p = $state.raw<BackupPreview | null>(null),
    mode = $state<BackupMode>('merge'),
    rules = $state(false),
    machine = $state(false),
    you = $state(''),
    pin = $state(''),
    error = $state<string | null>(null),
    busy = $state(false);
  const effect = $derived(p ? lines(p[mode]) : []),
    locked = $derived(!!session.me?.profile.has_pin),
    nothing = $derived(
      !effect.length &&
        !(rules && p?.settings.party.length) &&
        !(machine && p?.settings.machine.length),
    );
  function choose(m: BackupMode) {
    mode = m;
    rules = m === 'replace';
    machine = false;
  }
  async function preview(get: () => Promise<BackupPreview>) {
    if (reading) return;
    reading = true;
    try {
      p = await get();
      choose(suggest(p.replace));
      you = '';
      pin = '';
      error = null;
      open = true;
    } catch (e) {
      toast(errorText(e, READ_ERRORS()), 'bad');
    }
    reading = false;
    if (file) file.value = '';
  }
  /**
   * Accounts, scores and settings may all have changed, so reload this page and the user's own
   * data.
   */
  async function renew() {
    await Promise.allSettled([session.refresh(), store.load(), session.reload(), load()]);
  }
  async function undo(code?: string) {
    try {
      await backup.undo(code);
      toast(t('settings.backup.undone'));
      await renew();
    } catch (e) {
      toast(errorText(e, RESTORE_ERRORS()), 'bad');
    }
  }
  /** The error is shown at the bottom of the form; scroll it into view. */
  function fail(text: string) {
    error = text;
    void tick().then(() => form?.scrollIntoView({ block: 'end' }));
  }
  async function restore(e: SubmitEvent) {
    e.preventDefault();
    if (!p || busy || nothing) return;
    if (locked && !pin) {
      fail(t('settings.backup.pin_need'));
      return;
    }
    busy = true;
    error = null;
    const code = pin || undefined;
    try {
      const r = await backup.restore({
        id: p.id,
        mode,
        settings: rules,
        machine_settings: machine,
        you: you || undefined,
        pin: code,
      });
      open = false;
      toast(
        t('settings.backup.done'),
        'info',
        r.undo ? { label: t('settings.undo'), run: () => void undo(code) } : undefined,
      );
      await renew();
    } catch (x) {
      fail(errorText(x, RESTORE_ERRORS()));
    }
    pin = '';
    busy = false;
  }
</script>

<h3>{t('settings.backup.title')}</h3>
<Row id="backup">
  <Button onclick={save}><Download size={18} />{t('settings.backup.get')}</Button>
</Row>
<Row id="restore">
  <Button busy={reading} onclick={() => file?.click()}>
    <Upload size={18} />{t('settings.backup.choose')}
  </Button><input
    bind:this={file}
    type="file"
    accept=".karabackup"
    hidden
    onchange={(e) => {
      const f = e.currentTarget.files?.[0];
      if (f) void preview(() => backup.read(f));
    }}
  />
</Row>
<Row id="backup_copies" stack>
  {#if failed}<p class="line">{failed}<Button onclick={load}>{t('common.retry')}</Button></p>
  {:else if !copies}<p class="dim">{t('common.loading')}</p>
  {:else if !copies.length}<p class="dim">{t('settings.backup.none')}</p>
  {:else}<ul>
      {#each copies as c (c.id)}<li>
          <span class="num">
            {when(c.created_at)}<small>
              {t(`settings.backup.kind.${c.kind}`)}{t('common.sep.comma')}{bytes(c.bytes)}
            </small>
          </span><Button
            variant="ghost"
            busy={reading}
            onclick={() => preview(() => backup.open(c.id))}
          >
            {t('settings.backup.view')}
          </Button>
        </li>{/each}
    </ul>{/if}
</Row>

<Sheet bind:open title={t('settings.backup.sheet')}>
  {#if p}
    <p class="num">
      <b>{when(p.created_at)}</b><small>
        {[
          t('settings.backup.n_accounts', { n: p.counts.accounts }),
          counts(p.counts.performances, p.counts.favorites, p.counts.playlists),
        ]
          .filter(Boolean)
          .join(t('common.sep.and'))}
      </small>
    </p>
    <div class="mode">
      <Choice
        label={t('settings.backup.mode')}
        value={mode}
        options={(['merge', 'replace'] as const).map((v) => ({
          value: v,
          label: t(`settings.backup.${v}.l`),
          hint: t(`settings.backup.${v}.h`),
        }))}
        onchange={choose}
      />
    </div>
    <h4>{t('settings.backup.changes')}</h4>
    {#if effect.length}<ul class="fx">
        {#each effect as x (x.text)}<li class={{ bad: x.bad }}>{x.text}</li>{/each}
      </ul>{:else}<p class="dim">{t('settings.backup.same')}</p>{/if}
    {#if !p.you && p.accounts.some((a) => !a.here)}<div class="you">
        <span>
          <b>{t('settings.backup.you')}</b><small>{t('settings.backup.you_h')}</small>
        </span><Pick
          label={t('settings.backup.you')}
          value={you}
          options={[
            { value: '', label: t('settings.none') },
            ...p.accounts.filter((a) => !a.here).map((a) => ({ value: a.id, label: a.name })),
          ]}
          onchange={(v) => (you = v)}
        />
      </div>{/if}
    {#if p.settings.party.length}<Toggle
        label={t('settings.backup.rules')}
        hint={t('settings.backup.rules_h', { n: p.settings.party.length })}
        bind:checked={rules}
      />{/if}
    {#if p.settings.machine.length}<Toggle
        label={t('settings.backup.machine')}
        hint={t('settings.backup.machine_h', { n: p.settings.machine.length })}
        bind:checked={machine}
      />{/if}
    <form id="restore" bind:this={form} onsubmit={restore}>
      {#if locked}<Field
          label={t('settings.backup.pin')}
          type="password"
          inputmode="numeric"
          autocomplete="off"
          maxlength={32}
          bind:value={pin}
          {error}
        />{:else if error}<p class="bad" role="alert">{error}</p>{/if}
    </form>
  {/if}
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button
      type="submit"
      form="restore"
      variant={mode === 'replace' ? 'danger' : 'primary'}
      {busy}
      disabled={nothing}
    >
      {t('settings.backup.go')}
    </Button>{/snippet}
</Sheet>

<style>
  small {
    display: block;
    font-size: var(--t-xs);
    font-weight: 500;
    color: var(--ink-2);
  }
  b {
    font-weight: 700;
  }
  .line,
  .you {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }
  .you {
    justify-content: space-between;
    padding: 12px 0;
  }
  .you span {
    flex: 1 1 200px;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    padding: 6px 0;
  }
  .mode {
    margin: 16px 0;
  }
  h4 {
    font-size: var(--t-sm);
    margin-bottom: 4px;
  }
  .fx {
    margin-bottom: 14px;
  }
  .fx li {
    display: block;
    font-size: var(--t-sm);
    color: var(--ink-2);
    padding: 4px 0;
  }
  .fx .bad {
    color: var(--warn);
  }
  p.bad {
    color: var(--bad);
  }
  form {
    margin-top: 14px;
  }
</style>
