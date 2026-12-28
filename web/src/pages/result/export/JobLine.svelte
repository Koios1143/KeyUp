<script lang="ts">
  import { Download, RotateCw, Share2, X } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import { exports, type Item } from '@/lib/take/exports.svelte';
  import { aborted } from '@/lib/take/files';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Confirm from '../../settings/Confirm.svelte';
  /**
   * One export: progress and cancel, then download or share when done. `more` is how many are
   * queued behind it.
   */
  let {
    item,
    more = 0,
    named = true,
  }: { item: Item; more?: number; /** Show the song title */ named?: boolean } = $props();
  let ask = $state(false);
  const p = $derived(item.progress),
    r = $derived(item.result),
    run = $derived(item.state === 'run');
  const left = $derived(
    p?.left == null
      ? ''
      : p.left >= 90
        ? t('take.left_min', { n: Math.round(p.left / 60) })
        : t('take.left_sec', { n: Math.max(5, Math.ceil(p.left / 5) * 5) }),
  );
  const text = $derived.by(() => {
    if (item.state === 'failed') return item.error ?? '';
    if (r)
      return t('take.done_info', {
        len: clock(r.seconds * 1000),
        size: Math.max(1, Math.round(r.file.size / 1e6)),
      });
    if (exports.paused) return t('take.paused');
    if (!run || !p) return t('take.queued');
    return p.stage === 'mix'
      ? t('take.mixing')
      : p.stage === 'finish'
        ? t('take.finishing')
        : t('take.drawing', { n: Math.floor(p.ratio * 100) });
  });
  const canShare = $derived(!!r && !!navigator.canShare?.({ files: [r.file] }));
  async function share() {
    if (r)
      try {
        await navigator.share({ files: [r.file], title: item.title });
      } catch (e) {
        if (!aborted(e)) toast(t('take.share_failed'), 'bad');
      }
  }
</script>

<div class="job">
  {#if run}<progress
      max="1"
      value={p?.stage === 'mix' ? undefined : p?.ratio}
      aria-label={item.title}
    ></progress>{/if}
  <p role="status">
    {#if named}<b class="cut">{item.title}</b>{/if}{#if r}<span class={named ? 'wide' : 'on'}>
        {item.sound ? r.file.name.split('.').pop()!.toUpperCase() : t('take.done')}
      </span>{/if}<span class={['num', { bad: item.state === 'failed', on: !named }]}>
      {text}
    </span>{#if run && !exports.paused && left}<span class="num wide">
        {left}
      </span>{/if}{#if more}<span class="num wide">
        {t('take.more', { n: more })}
      </span>{/if}{#if r?.noVideo}<span class="wide">{t('take.no_video')}</span>{/if}
  </p>
  {#if r}{#if canShare}<IconButton label={t('take.share')} onclick={share}>
        <Share2 size={20} />
      </IconButton>{/if}<a class="dl" href={item.url} download={r.file.name}>
      <Download size={18} />{t('take.save')}
    </a>{:else if item.state === 'failed'}<IconButton
      label={t('common.retry')}
      onclick={() => exports.retry(item.id)}
    >
      <RotateCw size={20} />
    </IconButton>{/if}
  <IconButton
    label={t(item.state === 'run' || item.state === 'wait' ? 'take.cancel' : 'take.dismiss')}
    onclick={() => {
      if (run) ask = true;
      else exports.remove(item.id);
    }}
  >
    <X size={20} />
  </IconButton>
</div>
<Confirm
  bind:open={ask}
  title={t('take.stop_ask')}
  hint={t('take.stop_hint')}
  cancel={t('take.go_on')}
  action={t('take.stop')}
  onyes={() => {
    if (item.state === 'run') exports.remove(item.id);
  }}
/>

<style>
  .job {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 48px;
  }
  p {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 0 14px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  p b {
    flex: 0 1 auto;
    min-width: 0;
    color: var(--ink);
  }
  span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .on {
    color: var(--ink);
    font-weight: 700;
  }
  .bad {
    color: var(--bad);
    white-space: normal;
  }
  .dl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 40px;
    padding: 0 16px;
    border-radius: 99px;
    background: var(--accent);
    color: var(--on-accent);
    font-size: var(--t-sm);
    font-weight: 700;
    white-space: nowrap;
  }
  progress {
    position: absolute;
    inset: 0 0 auto;
    appearance: none;
    width: 100%;
    height: 2px;
    border: 0;
    background: var(--fill-2);
  }
  progress::-webkit-progress-bar {
    background: var(--fill-2);
  }
  progress::-webkit-progress-value {
    background: var(--accent);
  }
  progress::-moz-progress-bar {
    background: var(--accent);
  }
  @media (max-width: 759px) {
    .wide {
      display: none;
    }
    p {
      gap: 0 10px;
    }
    p b {
      flex: 0 2 auto;
    }
    p span {
      flex: 0 1 auto;
      min-width: 40%;
    }
    .on {
      min-width: 0;
    }
  }
</style>
