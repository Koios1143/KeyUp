<script lang="ts">
  import { badgeLook, GLYPH, SHAPE } from './badges';
  /**
   * Badge graphic. Size is set by the outer font-size (1em). Before it is earned, only the outline
   * shows, with progress drawn along it.
   */
  let {
    id,
    progress = 1,
    earned = true,
    label,
  }: { id: string; progress?: number; earned?: boolean; label?: string } = $props();
  const look = $derived(badgeLook(id));
  const text = $derived(look.text),
    size = $derived(text ? [23, 21, 17, 14][Math.min(3, text.length - 1)] : 0);
</script>

<svg
  viewBox="0 0 48 48"
  class={{ earned }}
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}
>
  <path class="body" d={SHAPE[look.shape]} />
  {#if !earned && progress > 0.005}<path
      class="go"
      d={SHAPE[look.shape]}
      pathLength="100"
      stroke-dasharray="{progress * 100} 100"
    />{/if}
  {#if text}<text x="24" y="24" dy=".355em" font-size={size}>{text}</text>{:else if look.glyph}<path
      class="glyph"
      d={GLYPH[look.glyph]}
    />{/if}
</svg>

<style>
  svg {
    width: 1em;
    height: 1em;
    flex: none;
    overflow: visible;
  }
  .body {
    fill: none;
    stroke: var(--fill-3);
    stroke-width: 2.5;
  }
  .earned .body {
    fill: var(--badge, var(--ink));
    stroke: none;
  }
  .go {
    fill: none;
    stroke: var(--ink);
    stroke-width: 2.5;
    stroke-linecap: round;
  }
  .glyph {
    fill: none;
    stroke: var(--ink-3);
    stroke-width: 2.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  text {
    fill: var(--ink-3);
    font-weight: 900;
    text-anchor: middle;
    letter-spacing: -0.03em;
  }
  .earned .glyph {
    stroke: var(--badge-ink, #0b0b0d);
  }
  .earned text {
    fill: var(--badge-ink, #0b0b0d);
  }
</style>
