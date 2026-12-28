<!-- One technique symbol, the same shape as on the stage pitch guide. -->
<script lang="ts">
  import type { SVGAttributes } from 'svelte/elements';
  import type { TechniqueStyle } from '@/lib/api/types';
  import type { Shown } from '@/stage/chart/hits';
  import { DISC, GLYPH, HUE, INK, INNER } from '@/stage/render/techniques';
  let {
    kind,
    look,
    ...rest
  }: { kind: Shown; look: TechniqueStyle } & SVGAttributes<SVGSVGElement> = $props();
</script>

<svg
  viewBox="-17 -17 34 34"
  fill="none"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  {...rest}
>
  {#if look === 'badge'}<circle r={DISC} fill={HUE[kind]} /><path
      d={GLYPH[kind]}
      transform="scale({INNER})"
      stroke={INK}
      stroke-width="3.6"
    />
  {:else}<path d={GLYPH[kind]} stroke="#000" stroke-opacity=".5" stroke-width="7" /><path
      d={GLYPH[kind]}
      stroke={look === 'line' ? 'currentColor' : HUE[kind]}
      stroke-width="3.4"
    />{/if}
</svg>
