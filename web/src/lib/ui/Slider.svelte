<script lang="ts">
  let {
    value = $bindable(0),
    min = 0,
    max = 1,
    step = 0.01,
    label,
    hideLabel = false,
    format,
    disabled = false,
    oninput,
    onchange,
  }: {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    label: string;
    hideLabel?: boolean;
    format?: (v: number) => string;
    disabled?: boolean;
    oninput?: (v: number) => void;
    onchange?: (v: number) => void;
  } = $props();
</script>

<label>
  <span class={{ sr: hideLabel }}>{label}</span>{#if format}<output class="num">
      {format(value)}
    </output>{/if}
  <input
    type="range"
    {min}
    {max}
    {step}
    {disabled}
    bind:value
    style:--v="{((value - min) / (max - min)) * 100}%"
    aria-valuetext={format?.(value)}
    oninput={() => oninput?.(value)}
    onchange={() => onchange?.(value)}
  />
</label>

<style>
  label {
    display: grid;
    grid-template-columns: 1fr auto;
    font-weight: 700;
    font-size: var(--t-sm);
  }
  output {
    color: var(--ink-2);
    font-weight: 500;
  }
  input {
    grid-column: 1 / -1;
    appearance: none;
    width: 100%;
    height: 44px;
    margin: -7px 0;
    background: none;
    cursor: pointer;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) var(--v), var(--fill-3) var(--v));
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 18px;
    height: 18px;
    margin-top: -7px;
    border-radius: 50%;
    background: var(--ink);
  }
  input::-moz-range-track {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-3);
  }
  input::-moz-range-progress {
    height: 4px;
    border-radius: 2px;
    background: var(--ink);
  }
  input::-moz-range-thumb {
    width: 18px;
    height: 18px;
    border: 0;
    border-radius: 50%;
    background: var(--ink);
  }
  input:disabled {
    opacity: 0.4;
  }
</style>
