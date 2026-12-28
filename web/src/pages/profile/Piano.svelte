<script lang="ts">
  import type { VocalRange } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { noteName } from '@/lib/ui/format';
  import { piano, zone } from './stats';
  let { range }: { range: VocalRange } = $props();
  const kb = $derived(piano(range)),
    W = 20,
    H = 86,
    at = (m: number) => {
      const k = kb.keys.find((x) => x.midi === Math.round(m))!;
      return ((k.x + k.w / 2) / kb.width) * 100;
    };
  const marks = $derived([
    { m: range.low, big: false },
    { m: range.p10, big: true },
    { m: range.p90, big: true },
    { m: range.high, big: false },
  ]);
  // When two notes are too close, the outer marker is hidden; the value is in the text below.
  const shown = $derived(
    marks.filter((x, i) => x.big || Math.abs(at(x.m) - at(marks[i === 0 ? 1 : 2].m)) > 9),
  );
</script>

<figure>
  <div class="names" aria-hidden="true">
    {#each shown as x (x.m)}<span class={{ big: x.big }} style:left="{at(x.m)}%">
        {noteName(x.m)}
      </span>{/each}
  </div>
  <svg
    viewBox="0 0 {kb.width * W} {H}"
    preserveAspectRatio="none"
    role="img"
    aria-label={t('profile.page.range_alt', {
      a: noteName(range.p10),
      b: noteName(range.p90),
      c: noteName(range.low),
      d: noteName(range.high),
    })}
  >
    {#each [false, true] as black (black)}{#each kb.keys.filter((k) => k.black === black) as k (k.midi)}<rect
          class={[zone(k.midi, range), { black }]}
          x={k.x * W + 1}
          width={k.w * W - 2}
          height={black ? H * 0.6 : H}
          rx="3"
        />{/each}{/each}
  </svg>
  <div class="oct" aria-hidden="true">
    {#each kb.keys.filter((k) => k.midi % 12 === 0) as k (k.midi)}<span
        style:left="{(k.x / kb.width) * 100}%"
      >
        {noteName(k.midi)}
      </span>{/each}
  </div>
</figure>

<style>
  .names,
  .oct {
    position: relative;
    height: 26px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .names span {
    position: absolute;
    transform: translateX(-50%);
  }
  .big {
    font-size: var(--t);
    font-weight: 900;
    color: var(--ink);
    bottom: 3px;
  }
  .oct {
    height: 22px;
    margin-top: 6px;
    color: var(--ink-3);
  }
  .oct span {
    position: absolute;
  }
  svg {
    width: 100%;
    height: calc(96px * var(--scale));
  }
  rect {
    fill: #34343a;
  }
  .black {
    fill: #101013;
    stroke: var(--bg);
    stroke-width: 2;
  }
  .ok {
    fill: var(--me);
  }
  .full {
    fill: color-mix(in srgb, var(--me) 38%, #1b1b1f);
  }
  .black.ok {
    fill: color-mix(in srgb, var(--me) 72%, #000);
  }
  .black.full {
    fill: color-mix(in srgb, var(--me) 24%, #0b0b0d);
  }
</style>
