<!-- 清單右邊唯一的按鈕：還沒點是白色的「點歌」；點過之後寫排在第幾首，按了可以取消或調整。 -->
<script lang="ts">
  import { ordered } from '@/app/queue/ordered.svelte';
  import type { Spot } from '@/app/queue/spots';
  import { t } from '@/lib/i18n';
  let {
    title,
    spot,
    disabled = false,
    busy = false,
    onadd,
    onspot,
  }: {
    title: string;
    spot: Spot | null;
    disabled?: boolean;
    busy?: boolean;
    onadd: () => void;
    /** 按「第 N 首」時，預設打開它的面板 */ onspot?: () => void;
  } = $props();
</script>

{#if spot?.at === 0}<span class="b">{t('order.playing')}</span>
{:else if spot}<button
    type="button"
    class="b num"
    aria-label={t('order.nth_label', { title, n: spot.at })}
    onclick={() => (onspot ? onspot() : ordered.show(spot.item, true))}
  >
    {t('order.nth', { n: spot.at })}
  </button>
{:else}<button
    type="button"
    class="b add"
    aria-label="{t('songs.add')}{t('common.sep.colon')}{title}"
    disabled={disabled || busy}
    aria-busy={busy || undefined}
    onclick={onadd}
  >
    {t('songs.add')}
  </button>{/if}

<style>
  .b {
    flex: none;
    display: inline-grid;
    place-items: center;
    min-width: 76px;
    min-height: 40px;
    padding: 0 16px;
    border-radius: 99px;
    font-weight: 700;
    font-size: var(--t-sm);
    white-space: nowrap;
    background: var(--fill-2);
    color: var(--ink-2);
    transition:
      background 0.18s,
      color 0.18s,
      transform 0.18s var(--ease);
    position: relative;
  }
  /* 看起來小一點，但按得到的範圍有 44px */
  button::after {
    content: '';
    position: absolute;
    inset: -4px -6px;
  }
  button:active {
    transform: scale(0.96);
  }
  .add {
    background: var(--accent);
    color: var(--on-accent);
  }
  .add:hover {
    background: color-mix(in srgb, var(--accent) 85%, #000);
  }
  .add:disabled {
    opacity: 0.35;
    cursor: default;
  }
</style>
