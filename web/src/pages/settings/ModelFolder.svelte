<script lang="ts">
  import { FolderOpen, X } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { api, type FolderCheck, type ModelFolder } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import { desktop } from '@/lib/state/updates.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { errorText } from './store.svelte';
  /**
   * Where the models are stored, with a button to move them. Shows nothing when the host cannot
   * tell. `onmoved` runs once they are at another place, where the free space differs.
   */
  let { onmoved }: { onmoved?: () => void } = $props();
  let info = $state.raw<ModelFolder | null>(null),
    open = $state(false),
    path = $state(''),
    found = $state.raw<FolderCheck | null>(null),
    bad = $state<string | null>(null),
    busy = $state(false),
    timer: ReturnType<typeof setTimeout> | undefined,
    typing: ReturnType<typeof setTimeout> | undefined,
    asked = 0;
  const moving = $derived(info?.moving ?? null),
    percent = $derived(Math.round((moving?.progress ?? 0) * 100)),
    same = $derived(!!found && found.path === info?.path),
    empty = $derived(found?.bytes === 0);

  async function load() {
    clearTimeout(timer);
    const was = info;
    try {
      info = await api.modelFolder();
    } catch {
      // While moving, a missed answer is only that.
      if (!was?.moving) return;
    }
    if (info?.moving) timer = setTimeout(load, 700);
    else if (was?.moving && info && info.path !== was.path) {
      toast(t('settings.models.folder.done', { path: info.path }));
      onmoved?.();
    }
  }
  onMount(() => {
    void load();
    return () => {
      clearTimeout(timer);
      clearTimeout(typing);
      asked++;
    };
  });

  /** Ask the host what it would do; it decides on the folder that is really used. */
  async function look(to: string) {
    const mine = ++asked;
    found = null;
    bad = null;
    if (!to.trim()) return;
    try {
      const r = await api.checkModelFolder(to.trim());
      if (mine === asked) found = r;
    } catch (e) {
      if (mine === asked) bad = explain(e);
    }
  }
  const explain = (e: unknown) =>
    errorText(e, {
      invalid_input: t('settings.models.folder.bad'),
      conflict: t('settings.models.folder.wait'),
    });
  async function pick() {
    const to = await desktop?.pickFolder?.(info?.path);
    if (!to) return false;
    path = to;
    void look(to);
    return true;
  }
  /** In the desktop app the system dialog comes first; canceling it changes nothing. */
  async function change() {
    path = '';
    found = null;
    bad = null;
    if (!desktop?.pickFolder || (await pick())) open = true;
  }
  async function move(to: string | null) {
    busy = true;
    try {
      const before = info?.path;
      info = await api.moveModels(to);
      open = false;
      if (info.moving) timer = setTimeout(load, 300);
      else if (info.path !== before) onmoved?.();
    } catch (e) {
      bad = explain(e);
    }
    busy = false;
  }
  async function stop() {
    try {
      await api.stopMoving();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    await load();
  }
</script>

{#if info}
  <div class="line">
    <p class="path">{moving?.path ?? info.path}</p>
    {#if !moving && !info.fixed}<Button onclick={change}>
        {t('settings.models.folder.change')}
      </Button>{/if}
  </div>
  {#if moving}
    <div class="prog">
      <span class="num" role="status">
        {moving.cleaning
          ? t('settings.models.folder.cleaning')
          : t('settings.models.folder.moving', { n: percent })}
      </span>
      {#if !moving.cleaning}<IconButton label={t('settings.models.folder.stop')} onclick={stop}>
          <X size={20} />
        </IconButton>{/if}
      <i
        role="progressbar"
        aria-label={t('settings.items.model_folder.l')}
        aria-valuenow={percent}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <u style:transform="scaleX({moving.progress})"></u>
      </i>
    </div>
    <p class="small">{t('settings.models.folder.meanwhile')}</p>
  {:else if info.error}<p class="small warn" role="alert">
      {t('settings.models.folder.failed', { e: t(`error.${info.error.code}`) })}
    </p>
  {:else if info.missing}<p class="small warn" role="alert">
      {t('settings.models.folder.missing')}
    </p>
  {:else if info.fixed}<p class="small">{t('settings.models.folder.fixed')}</p>
  {:else if info.free_bytes !== null}<p class="small num">
      {t('settings.models.folder.free', { size: bytes(info.free_bytes) })}
    </p>{/if}

  <Sheet bind:open title={t('settings.models.folder.title')} center>
    <div class="line">
      <input
        bind:value={path}
        placeholder={info.default_path.startsWith('/') ? '/mnt/disk/KeyUp' : 'D:\\KeyUp'}
        aria-label={t('settings.models.folder.path')}
        aria-invalid={!!bad}
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        oninput={() => {
          asked++;
          found = null;
          bad = null;
          clearTimeout(typing);
          typing = setTimeout(() => look(path), 400);
        }}
      />
      {#if desktop?.pickFolder}<IconButton
          label={t('settings.models.folder.pick')}
          onclick={() => void pick()}
        >
          <FolderOpen size={20} />
        </IconButton>{/if}
    </div>
    <div class="answer" aria-live="polite">
      {#if bad}<p class="bad">{bad}</p>
      {:else if same}<p class="dim">{t('settings.models.folder.same')}</p>
      {:else if found}
        <dl class="num">
          <dt>{t('settings.models.folder.path')}</dt>
          <dd>{found.path}</dd>
          <dt>{t('settings.models.folder.size')}</dt>
          <dd>{empty ? t('settings.models.folder.nothing') : bytes(found.bytes)}</dd>
          {#if found.free_bytes !== null}<dt>{t('settings.dl.free')}</dt>
            <dd>{bytes(found.free_bytes)}</dd>{/if}
        </dl>
        {#if !found.fits}<p class="warn" role="alert">{t('settings.models.folder.full')}</p>
        {:else if !empty}<p class="dim">{t('settings.models.folder.hint')}</p>{/if}
      {:else}<p class="dim">{t('settings.models.folder.ask')}</p>{/if}
    </div>
    {#snippet footer()}{#if info && info.path !== info.default_path}<Button
          variant="ghost"
          disabled={busy}
          onclick={() => move(null)}
        >
          {t('settings.models.folder.reset')}
        </Button>{/if}<Button variant="ghost" onclick={() => (open = false)}>
        {t('common.cancel')}
      </Button><Button
        variant="primary"
        {busy}
        disabled={!found?.fits || same}
        onclick={() => move(found!.path)}
      >
        {empty ? t('settings.models.folder.use') : t('settings.models.folder.go')}
      </Button>{/snippet}
  </Sheet>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 10px 16px;
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-weight: 700;
  }
  .small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    max-width: 60ch;
    text-wrap: pretty;
  }
  .warn,
  .small.warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  input {
    flex: 1;
    min-width: 0;
    min-height: var(--ctl);
    padding: 0 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    caret-color: var(--accent);
  }
  input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  input::placeholder {
    color: var(--ink-3);
  }
  .answer {
    min-height: 7em;
    margin-top: 14px;
    text-wrap: pretty;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 4px 20px;
    margin: 0 0 10px;
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    margin: 0;
    font-weight: 700;
    overflow-wrap: anywhere;
  }
  .prog {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    max-width: 420px;
    font-size: var(--t-xs);
  }
  .prog i {
    grid-column: 1 / -1;
    height: 4px;
    margin-bottom: 8px;
    border-radius: 2px;
    background: var(--fill-3);
    overflow: hidden;
  }
  .prog u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.4s linear;
  }
</style>
