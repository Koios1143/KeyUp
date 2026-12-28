<script lang="ts">
  import type { Section } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { clock } from '@/lib/ui/format';
  let {
    pos,
    duration,
    sections,
    loop,
    from,
    disabled = false,
    onseek,
  }: {
    disabled?: boolean;
    pos: number;
    duration: number;
    sections: Section[];
    loop: [number, number] | null;
    from: number | null;
    onseek: (ms: number) => void;
  } = $props();
  /**
   * While dragging, show the position in hand and jump only on release. The keyboard jumps
   * immediately.
   */
  let drag = $state<number | null>(null),
    hover = $state<number | null>(null),
    w = $state(1);
  const v = $derived(Math.min(duration, drag ?? pos)),
    pc = (ms: number) => `${(Math.min(duration, Math.max(0, ms)) / duration) * 100}%`,
    name = (ms: number) => {
      const s = sections.find((x) => ms >= x.start_ms && ms < x.end_ms);
      return s ? t(`stage.section.${s.kind}`) : '';
    },
    tip = $derived(drag ?? hover);
</script>

<div class="seek num">
  <span>{clock(v)}</span>
  <div
    class="bar"
    bind:clientWidth={w}
    onpointermove={(e) => {
      const r = e.currentTarget.getBoundingClientRect();
      hover = ((e.clientX - r.left) / r.width) * duration;
    }}
    onpointerleave={() => (hover = null)}
    role="presentation"
  >
    <i class="rail"></i>{#each sections as s (s.start_ms)}<i
        class={['sec', { chorus: s.kind === 'chorus' }]}
        style:left={pc(s.start_ms)}
        style:width="calc({pc(s.end_ms - s.start_ms)} - 2px)"
      ></i>{/each}
    <i class="done" style:width={pc(v)}></i>
    {#if loop}<i class="loop" style:left={pc(loop[0])} style:width={pc(loop[1] - loop[0])}
      ></i>{:else if from !== null}<i class="loop from" style:left={pc(from)}></i>{/if}
    <input
      type="range"
      {disabled}
      min="0"
      max={duration}
      step="1000"
      value={v}
      aria-label={t('stage.dock.seek')}
      aria-valuetext="{clock(v)} {name(v)}"
      onpointerdown={() => (drag = pos)}
      oninput={(e) => {
        const x = +e.currentTarget.value;
        if (drag !== null) drag = x;
        else onseek(x);
      }}
      onchange={(e) => {
        if (drag !== null) {
          onseek(+e.currentTarget.value);
          drag = null;
        }
      }}
      onpointerup={() => setTimeout(() => (drag = null))}
    />
    {#if tip !== null && w > 300}<output style:left={pc(tip)}>{name(tip)} {clock(tip)}</output>{/if}
  </div>
  <span>{clock(duration)}</span>
</div>

<style>
  .seek {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .bar {
    position: relative;
    height: 32px;
  }
  i {
    position: absolute;
    top: 14px;
    height: 4px;
    border-radius: 2px;
    pointer-events: none;
  }
  .rail {
    inset: 14px 0 auto;
    background: var(--fill-2);
  }
  .sec {
    background: var(--fill-2);
  }
  .chorus {
    background: rgb(255 255 255 / 0.42);
  }
  .done {
    left: 0;
    background: var(--ink);
  }
  .loop {
    top: 9px;
    height: 14px;
    background: color-mix(in srgb, var(--accent) 26%, transparent);
    border-inline: 2px solid var(--accent);
    border-radius: 3px;
  }
  .from {
    width: 2px;
    border-right: 0;
  }
  input:disabled {
    cursor: default;
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    appearance: none;
    background: none;
    cursor: pointer;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border-radius: 50%;
    background: var(--ink);
  }
  input::-moz-range-thumb {
    width: 16px;
    height: 16px;
    border: 0;
    border-radius: 50%;
    background: var(--ink);
  }
  output {
    position: absolute;
    bottom: 30px;
    translate: -50%;
    padding: 3px 10px;
    border-radius: 8px;
    background: #000;
    color: var(--ink);
    font-size: var(--t-xs);
    font-weight: 700;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
