<script lang="ts">
  import { Download, Share2 } from '@lucide/svelte';
  import type { Performance, Profile, Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { renderShare, SHARE_SIZE, type ShareKind } from './share';
  let {
    open = $bindable(false),
    perf,
    song,
    profile,
  }: { open?: boolean; perf: Performance; song: Song | null; profile: Profile | null } = $props();
  let kind = $state<ShareKind>(innerWidth < 760 ? 'tall' : 'wide'),
    blob = $state.raw<Blob | null>(null),
    url = $state<string | null>(null),
    failed = $state(false),
    run = 0;
  $effect(() => {
    if (!open) return;
    const n = ++run,
      k = kind,
      el = document.createElement('canvas');
    blob = null;
    failed = false;
    renderShare(k, perf, song, profile, el)
      .then(
        () =>
          new Promise<Blob>((ok, no) =>
            el.toBlob((b) => (b ? ok(b) : no(new Error('png'))), 'image/png'),
          ),
      )
      .then(
        (b) => {
          if (n === run) blob = b;
        },
        () => {
          if (n === run) failed = true;
        },
      );
  });
  $effect(() => {
    if (!blob) return;
    const u = URL.createObjectURL(blob);
    url = u;
    return () => {
      URL.revokeObjectURL(u);
      url = null;
    };
  });
  const name = $derived(
      `${t('profile.result.file', { title: perf.song_title }).replace(/[\\/:*?"<>|]/g, '_')}.png`,
    ),
    file = $derived(blob ? new File([blob], name, { type: 'image/png' }) : null),
    can = $derived(!!file && !!navigator.canShare?.({ files: [file] }));
  async function send() {
    if (!file) return;
    try {
      await navigator.share({ files: [file], title: perf.song_title });
    } catch (e) {
      if ((e as Error).name !== 'AbortError') toast(t('profile.result.share_failed'), 'bad');
    }
  }
</script>

<Sheet bind:open title={t('profile.result.share_title')} center>
  <Segmented
    label={t('profile.result.share_title')}
    options={[
      { value: 'wide', label: t('profile.result.wide') },
      { value: 'tall', label: t('profile.result.tall') },
    ]}
    bind:value={kind}
  />
  <div class={['pic', kind]} style:aspect-ratio={SHARE_SIZE[kind].join('/')}>
    {#if url}<img src={url} alt={name} />{:else}<p role="status">
        {t(failed ? 'profile.result.share_failed' : 'profile.result.making')}
      </p>{/if}
  </div>
  {#snippet footer()}{#if can}<Button onclick={send}>
        <Share2 size={20} />{t('profile.result.send')}
      </Button>{/if}{#if url}<a class="dl" href={url} download={name}>
        <Download size={20} />{t('profile.result.download')}
      </a>{/if}{/snippet}
</Sheet>

<style>
  .pic {
    display: grid;
    place-items: center;
    margin: 16px auto 0;
    border-radius: 10px;
    overflow: hidden;
    background: var(--fill);
    max-width: 100%;
  }
  .tall {
    height: min(54dvh, 640px);
  }
  img {
    width: 100%;
    height: 100%;
  }
  p {
    color: var(--ink-2);
    padding: 20px;
    text-align: center;
  }
  .dl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    padding: 0 calc(20px * var(--scale));
    border-radius: 99px;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 700;
  }
  .dl:focus-visible {
    border-radius: 99px;
  }
</style>
