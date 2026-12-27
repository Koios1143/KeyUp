<script lang="ts">
  import { ChevronDown, RotateCcw } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import type { MonitorMode, VoiceFx } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '../Button.svelte';
  import Segmented from '../Segmented.svelte';
  import Slider from '../Slider.svelte';
  import Toggle from '../Toggle.svelte';
  import {
    type BuiltIn,
    FX_FEATURES,
    type FxFeature,
    HARMONIES,
    NEEDS,
    presetFx,
    PRESETS,
    REVERBS,
  } from './fx';
  /**
   * Microphone effects. `onchange` is called repeatedly while dragging (at most once every 60 ms),
   * and always once more with the final value on release.
   * `monitor`: the monitoring method; no restriction when omitted (for example when editing
   * personal preferences). `compact`: only the presets and two common sliders.
   * `available`: effects this playback environment can do; others are hidden. `disabled`: without
   * permission.
   */
  type Props = {
    value: VoiceFx;
    onchange: (v: VoiceFx) => void;
    monitor?: MonitorMode;
    compact?: boolean;
    available?: readonly FxFeature[];
    disabled?: boolean;
  };
  let {
    value,
    onchange,
    monitor,
    compact = false,
    available = FX_FEATURES,
    disabled = false,
  }: Props = $props();
  let draft = $state.raw<VoiceFx | null>(null),
    open = $state(false),
    sendAt = 0,
    later: ReturnType<typeof setTimeout> | undefined,
    settle: ReturnType<typeof setTimeout> | undefined;
  // Keep the just-changed value on screen and follow value only after the parent or server has
  // updated, so the slider does not jump back to the old position
  const v = $derived(draft ?? value),
    has = (f: FxFeature) => available.includes(f),
    off = $derived(disabled || monitor === 'off'),
    dry = $derived(monitor === 'hardware'),
    no = (p: BuiltIn) => {
      const n = NEEDS[p];
      return !!n && dry;
    };
  const list = $derived(
    PRESETS.filter((p) => {
      const n = NEEDS[p];
      return !n || available.includes(n);
    }),
  );
  function push(next: VoiceFx, now = false) {
    draft = next;
    clearTimeout(later);
    clearTimeout(settle);
    const send = () => {
        sendAt = performance.now();
        later = undefined;
        onchange(next);
      },
      wait = 60 - (performance.now() - sendAt);
    if (now || wait <= 0) send();
    else later = setTimeout(send, wait);
    settle = setTimeout(() => (draft = null), 700);
  }
  const set = (p: Partial<VoiceFx>, now = false) => push({ ...v, ...p, preset: 'custom' }, now),
    preset = (p: BuiltIn) => push(presetFx(p), true);
  // When the panel closes, send the last value not yet sent
  onDestroy(() => {
    clearTimeout(settle);
    if (later !== undefined) {
      clearTimeout(later);
      if (draft) onchange(draft);
    }
  });
  const pct = (n: number) => `${Math.round(n * 100)}%`,
    db = (n: number) => `${n > 0 ? '+' : n < 0 ? '−' : ''}${Math.abs(n)} dB`,
    semi = (n: number) =>
      t('stage.fx.semitones', { n: `${n > 0 ? '+' : n < 0 ? '−' : ''}${Math.abs(n)}` }),
    ms = (n: number) => t('stage.fx.ms', { n: Math.round(n) });
</script>

{#snippet range(
  key: { [K in keyof VoiceFx]: VoiceFx[K] extends number ? K : never }[keyof VoiceFx],
  format: (n: number) => string,
  min = 0,
  max = 1,
  step = 0.01,
  stop = false,
)}
  <Slider
    label={t(`stage.fx.${key}`)}
    value={v[key]}
    {min}
    {max}
    {step}
    {format}
    disabled={off || stop}
    oninput={(n) => set({ [key]: n })}
    onchange={(n) => set({ [key]: n }, true)}
  />
{/snippet}

<div class="fx">
  {#if monitor === 'off'}<p class="why" role="note">{t('stage.fx.off_hint')}</p>{/if}
  <div class="pre" role="group" aria-label={t('stage.fx.presets')}>
    {#each list as p (p)}<button
        type="button"
        aria-pressed={v.preset === p}
        disabled={off || no(p)}
        onclick={() => preset(p)}
      >
        {t(`stage.fx.preset.${p}`)}
      </button>{/each}
  </div>
  {#if compact && dry && list.some(no)}<p class="why" role="note">
      {t('stage.fx.hardware_hint')}
    </p>{/if}
  {#if v.preset === 'custom'}<p class="own">{t('stage.fx.custom')}</p>{/if}
  <div class="two">
    {#if has('echo')}{@render range('echo', pct)}{/if}{#if has('reverb')}{@render range(
        'reverb',
        pct,
      )}{/if}
  </div>
  {#if !compact}
    <button type="button" class="more" aria-expanded={open} onclick={() => (open = !open)}>
      {t('stage.fx.advanced')}<ChevronDown size={20} aria-hidden="true" />
    </button>
    {#if open}
      {#if has('echo')}<section>
          <h4>{t('stage.fx.echo')}</h4>
          <Toggle
            label={t('stage.fx.echo_sync')}
            hint={t('stage.fx.echo_sync_hint')}
            checked={v.echo_sync}
            disabled={off}
            onchange={(on) => set({ echo_sync: on }, true)}
          />{@render range('echo_ms', ms, 40, 800, 10, v.echo_sync)}{@render range(
            'echo_feedback',
            pct,
            0,
            0.85,
          )}
        </section>{/if}
      {#if has('reverb')}<section>
          <h4>{t('stage.fx.reverb_kind')}</h4>
          <fieldset disabled={off}>
            <Segmented
              label={t('stage.fx.reverb_kind')}
              value={v.reverb_kind}
              options={REVERBS.map((value) => ({ value, label: t(`stage.fx.reverbs.${value}`) }))}
              onchange={(reverb_kind) => set({ reverb_kind }, true)}
            />
          </fieldset>
        </section>{/if}
      {#if has('eq')}<section>
          <h4>{t('stage.fx.eq')}</h4>
          {@render range('bass_db', db, -12, 12, 0.5)}{@render range(
            'mid_db',
            db,
            -12,
            12,
            0.5,
          )}{@render range('treble_db', db, -12, 12, 0.5)}
        </section>{/if}
      {#if has('compressor') || has('deesser')}<section>
          <h4>{t('stage.fx.dynamics')}</h4>
          {#if has('compressor')}{@render range(
              'compressor',
              pct,
            )}{/if}{#if has('deesser')}{@render range('deesser', pct)}{/if}
        </section>{/if}
      {#if has('tune') || has('voice')}<section>
          <h4>{t('stage.fx.pitch')}</h4>
          {#if dry}<p class="why" role="note">
              {t('stage.fx.hardware_hint')}
            </p>{/if}{#if has('tune')}{@render range(
              'tune',
              pct,
              0,
              1,
              0.01,
              dry,
            )}{/if}{#if has('voice')}{@render range(
              'voice_shift',
              semi,
              -12,
              12,
              1,
              dry,
            )}{@render range('voice_formant', semi, -6, 6, 0.5, dry)}{/if}
        </section>{/if}
      {#if has('harmony')}<section>
          <h4>{t('stage.fx.harmony')}</h4>
          <fieldset disabled={off}>
            <Segmented
              label={t('stage.fx.harmony')}
              value={v.harmony}
              options={HARMONIES.map((value) => ({
                value,
                label: t(`stage.fx.harmonies.${value}`),
              }))}
              onchange={(harmony) => set({ harmony }, true)}
            />
          </fieldset>
          {#if v.harmony !== 'off'}{@render range('harmony_level', pct)}{/if}
        </section>{/if}
      <div class="end">
        <Button
          variant="ghost"
          disabled={off || v.preset === 'karaoke'}
          onclick={() => preset('karaoke')}
        >
          <RotateCcw size={20} />{t('stage.fx.reset')}
        </Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .fx {
    display: grid;
    gap: 10px;
    container-type: inline-size;
    min-width: 0;
  }
  .why {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .own {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .pre {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 4px;
  }
  .pre button {
    min-height: var(--ctl);
    padding: 0 4px;
    border-radius: var(--radius);
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
    white-space: nowrap;
    transition: background 0.18s;
  }
  .pre button:hover:not(:disabled) {
    background: var(--fill);
    color: var(--ink);
  }
  .pre [aria-pressed='true'] {
    background: var(--fill-3);
    color: var(--ink);
  }
  .pre button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .two {
    display: grid;
    gap: 2px 28px;
  }
  @container (min-width: 520px) {
    .two {
      grid-template-columns: 1fr 1fr;
    }
  }
  .more {
    display: flex;
    align-items: center;
    gap: 6px;
    justify-self: start;
    min-height: var(--ctl);
    font-weight: 700;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .more:hover {
    color: var(--ink);
  }
  .more :global(svg) {
    transition: transform 0.18s;
  }
  .more[aria-expanded='true'] :global(svg) {
    transform: rotate(180deg);
  }
  section {
    display: grid;
    gap: 6px;
    padding-bottom: 12px;
    min-width: 0;
  }
  h4 {
    font-size: var(--t);
    font-weight: 700;
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  fieldset:disabled {
    opacity: 0.4;
  }
</style>
