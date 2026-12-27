<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { desktop, updates } from '@/lib/state/updates.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Row from './Row.svelte';
  import { hint, label } from './sections';
  const u = $derived(session.isOwner && desktop?.update ? updates.now : null);
  onMount(() => {
    if (desktop?.update) void updates.read();
  });
  const note = $derived(
    !u
      ? null
      : u.state === 'failed'
        ? t(u.offline ? 'settings.update.offline' : 'settings.update.failed')
        : u.state === 'available' && !u.can_install
          ? t('settings.update.manual')
          : null,
  );
  const status = $derived(
    !u
      ? ''
      : u.state === 'checking'
        ? t('settings.update.checking')
        : u.state === 'latest'
          ? t('settings.update.latest')
          : u.state === 'available'
            ? t('settings.update.found', { v: u.version })
            : u.state === 'installing'
              ? t('settings.update.installing')
              : u.state === 'downloading'
                ? t('settings.update.downloading', {
                    n: u.total ? Math.round((u.done / u.total) * 100) : 0,
                  })
                : '',
  );
  const SOFT: [string, string, string][] = [
    ['Svelte', 'MIT', 'https://svelte.dev'],
    ['Lucide', 'ISC', 'https://lucide.dev'],
    ['Noto Sans CJK', 'OFL-1.1', 'https://fonts.google.com/noto'],
    ['axum、tokio', 'MIT', 'https://github.com/tokio-rs'],
    ['ONNX Runtime', 'MIT', 'https://onnxruntime.ai'],
    ['PyTorch', 'BSD-3-Clause', 'https://pytorch.org'],
  ];
  const TOOLS: [string, string, string][] = [
    ['yt-dlp', 'GPL-3.0+', 'https://github.com/yt-dlp/yt-dlp'],
    ['FFmpeg', 'LGPL-2.1+／GPL-2.0+', 'https://ffmpeg.org'],
    ['Deno', 'MIT', 'https://deno.com'],
    ['uv', 'Apache-2.0／MIT', 'https://github.com/astral-sh/uv'],
  ];
</script>

{#snippet list(items: [string, string, string][])}<ul>
    {#each items as [n, l, u] (n)}<li>
        <a href={u} target="_blank" rel="noreferrer">{n}</a><span class="dim">{l}</span>
      </li>{/each}
  </ul>{/snippet}
<Row id="version" {note}>
  <b class="num">{session.info?.version}</b>
  {#if u}
    {#if status}<span class="dim num" role="status">{status}</span>{/if}
    {#if u.state === 'available'}<Button
        variant="primary"
        onclick={() => (u.can_install ? updates.install() : desktop!.update!.page())}
      >
        {t(u.can_install ? 'settings.update.now' : 'settings.update.page')}
      </Button>
    {:else if u.state !== 'downloading' && u.state !== 'installing'}<Button
        busy={u.state === 'checking'}
        onclick={() => updates.check()}
      >
        {t('settings.update.check')}
      </Button>{/if}
  {/if}
</Row>
{#if u}<div class="row" id="s-auto_update">
    <Toggle
      checked={u.auto}
      label={label('auto_update')}
      hint={hint('auto_update')}
      onchange={(on) => void updates.auto(on)}
    />
  </div>{/if}
{#if desktop?.showOptions}<Row id="desktop">
    <Button onclick={() => desktop?.showOptions?.()}>{t('settings.about.desktop_open')}</Button>
  </Row>{/if}
<p class="dim note">{t('settings.about.notice')}</p>
<Row id="licenses" stack>
  <h4>{t('settings.about.software')}</h4>
  {@render list(SOFT)}
  <h4>{t('settings.about.tools')}</h4>
  {@render list(TOOLS)}
  <p class="dim all">
    <a class="u" href="/licenses.txt" target="_blank">{t('settings.about.all_licenses')}</a>
  </p>
  {#if session.isOwner}<h4>{t('settings.about.models')}</h4>
    <p class="dim">
      {t('settings.about.models_hint')}<a class="u" href="/settings/models?f=models">
        {t('settings.about.open_models')}
      </a>
    </p>{/if}
</Row>

<style>
  .note {
    max-width: 60ch;
    padding: 6px 0 14px;
  }
  h4 {
    font-size: var(--t-sm);
    margin: 18px 0 2px;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 20px;
    min-height: 40px;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }
  li a {
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
  }
  a:hover,
  .u {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .all .u {
    margin-left: 0;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
  }
  .u {
    margin-left: 10px;
    color: var(--ink);
    font-weight: 700;
  }
</style>
