<!--
  The only button on the right of the list: a white "Request" before requesting; afterwards it shows
  the position in the queue, and pressing it allows canceling or adjusting.
-->
<script lang="ts">
  import { ordered } from '@/app/queue/ordered.svelte';
  import type { Spot } from '@/app/queue/spots';
  import { t } from '@/lib/i18n';
  let {
    title,
    label = t('songs.add'),
    spot,
    disabled = false,
    busy = false,
    onadd,
    onspot,
  }: {
    title: string;
    label?: string;
    spot: Spot | null;
    disabled?: boolean;
    busy?: boolean;
    onadd: () => void;
    /** Pressing "number N" opens its panel by default */
    onspot?: () => void;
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
    aria-label="{label}{t('common.sep.colon')}{title}"
    disabled={disabled || busy}
    aria-busy={busy || undefined}
    onclick={onadd}
  >
    {label}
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
  /* Looks smaller, but the tappable area is 44px. */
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
