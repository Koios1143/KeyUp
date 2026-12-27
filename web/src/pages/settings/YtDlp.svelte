<script lang="ts">
  import { onMount } from 'svelte';
  import { type ToolInfo, upkeep } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Row from './Row.svelte';
  import { errorText } from './store.svelte';

  /**
   * yt-dlp version, update and rollback. The update runs on the server, with progress read every
   * second meanwhile.
   */
  let tool = $state.raw<ToolInfo | null>(null),
    failed = $state<string | null>(null),
    busy = $state(false),
    timer: ReturnType<typeof setTimeout> | undefined,
    live = true,
    from: string | null | undefined;
  const now = $derived(tool?.updating ?? null);
  function take(list: ToolInfo[]) {
    if (!live) return;
    tool = list.find((x) => x.id === 'yt-dlp') ?? null;
    clearTimeout(timer);
    if (tool?.updating) timer = setTimeout(load, 1000);
    else if (from !== undefined && tool) {
      if (!tool.error)
        toast(
          tool.version === from
            ? t('settings.import.yt_latest')
            : t('settings.import.yt_updated', { v: tool.version ?? '' }),
        );
      from = undefined;
    }
  }
  async function load() {
    failed = null;
    try {
      take(await upkeep.tools());
    } catch (e) {
      if (live) failed = errorText(e);
    }
  }
  onMount(() => {
    void load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });
  async function run(f: () => Promise<ToolInfo[]>) {
    busy = true;
    try {
      take(await f());
    } catch (e) {
      from = undefined;
      toast(errorText(e), 'bad');
      void load();
    }
    busy = false;
  }
  const update = () => {
    from = tool?.version ?? null;
    return run(() => upkeep.updateTool('yt-dlp'));
  };
  async function back() {
    const v = tool!.previous!;
    await run(() => upkeep.rollbackTool('yt-dlp'));
    if (tool?.version === v) toast(t('settings.import.yt_back_done', { v }));
  }
  const text = $derived(
    !tool
      ? ''
      : now
        ? now.phase === 'downloading' && now.bytes_total
          ? t('settings.models.downloading', {
              n: Math.round((now.bytes_done / now.bytes_total) * 100),
            })
          : t(
              now.phase === 'checking'
                ? 'settings.models.checking'
                : now.phase === 'installing'
                  ? 'settings.import.yt_installing'
                  : 'settings.import.yt_resolving',
            )
        : (tool.version ?? t('settings.import.yt_missing')),
  );
  const note = $derived(
    now?.phase === 'checking'
      ? t('common.scanning')
      : !tool || now
        ? null
        : tool.error
          ? t('settings.import.yt_failed', { e: t(`error.${tool.error.code}`) })
          : tool.state === 'broken'
            ? t('settings.import.yt_broken')
            : tool.state === 'outdated'
              ? t('settings.import.yt_old')
              : tool.origin === 'custom'
                ? t('settings.import.yt_custom')
                : null,
  );
</script>

<Row id="ytdlp" {note}>
  {#if failed}<span class="dim">{failed}</span><Button onclick={load}>{t('common.retry')}</Button>
  {:else}
    <span class="num" aria-live="polite">{tool ? text : t('common.loading')}</span>
    {#if tool && tool.origin !== 'custom'}
      {#if tool.previous && !now}<Button variant="ghost" {busy} onclick={back}>
          {t('settings.import.yt_back', { v: tool.previous })}
        </Button>{/if}
      <Button busy={busy || !!now} onclick={update}>
        {tool.state === 'missing' ? t('settings.download') : t('settings.import.yt_update')}
      </Button>
    {/if}
  {/if}
</Row>
