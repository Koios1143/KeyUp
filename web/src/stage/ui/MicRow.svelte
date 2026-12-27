<script lang="ts">
  import { ChevronDown, Trash2 } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import type { MonitorMode, VoiceFx } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import type { FxFeature } from '@/lib/ui/voice-fx/fx';
  import VoiceFxPanel from '@/lib/ui/voice-fx/VoiceFxPanel.svelte';
  import type { MicSetup } from '../engine/mics';
  /**
   * One microphone of this device: device, volume, effects and capture options. Shared by the
   * stage's microphone panel and the side panel of the song selection page.
   */
  type Props = {
    index: number;
    mic: MicSetup;
    devs: { id: string; label: string }[];
    fx: VoiceFx;
    available: readonly FxFeature[];
    monitor?: MonitorMode;
    compact?: boolean;
    /** Current status */
    note?: string;
    bad?: boolean;
    /** Level meter */
    meter: Snippet;
    onedit: (p: Partial<MicSetup>, later?: boolean) => void;
    onfx: (fx: VoiceFx) => void;
    onremove: () => void;
  };
  let {
    index,
    mic,
    devs,
    fx,
    available,
    monitor,
    compact = false,
    note = '',
    bad = false,
    meter,
    onedit,
    onfx,
    onremove,
  }: Props = $props();
  const db = (v: number) => `${v > 0 ? '+' : ''}${v} dB`;
</script>

<section>
  <header>
    <h3>{t('stage.mic.singer_n', { n: index + 1 })}</h3>
    {#if note}<span class={['dim', { bad }]}>{note}</span>{/if}<IconButton
      label={t('stage.mic.remove')}
      onclick={onremove}
    >
      <Trash2 size={20} />
    </IconButton>
  </header>
  {@render meter()}
  <label class="dev">
    <span>{t('stage.mic.device')}</span><select
      value={mic.deviceId}
      onchange={(e) =>
        onedit({
          foreign: false,
          deviceId: e.currentTarget.value,
          label: devs.find((d) => d.id === e.currentTarget.value)?.label ?? '',
        })}
    >
      <option value="">{t('stage.mic.fallback')}</option>{#each devs as d (d.id)}<option
          value={d.id}
        >
          {d.label || t('stage.mic.device')}
        </option>{/each}{#if mic.deviceId && !devs.some((d) => d.id === mic.deviceId)}<option
          value={mic.deviceId}
        >
          {mic.label || t('stage.mic.missing')}
        </option>{/if}
    </select>
  </label>
  <Slider
    label={t('stage.mic.gain')}
    min={-24}
    max={24}
    step={1}
    value={mic.gainDb}
    format={db}
    oninput={(v) => onedit({ gainDb: v }, true)}
  />
  {#if !compact || monitor !== 'off'}<h3>{t('stage.fx.title')}</h3>
    <VoiceFxPanel value={fx} {available} {monitor} {compact} onchange={onfx} />{/if}
  {#if !compact}<details>
      <summary>{t('stage.mic.capture')}<ChevronDown size={20} aria-hidden="true" /></summary>
      <p class="dim">{t('stage.mic.process_hint')}</p>
      <Toggle
        label={t('stage.mic.echo')}
        checked={mic.echoCancellation}
        onchange={(on) => onedit({ echoCancellation: on })}
      /><Toggle
        label={t('stage.mic.noise')}
        checked={mic.noiseSuppression}
        onchange={(on) => onedit({ noiseSuppression: on })}
      /><Toggle
        label={t('stage.mic.agc')}
        checked={mic.autoGainControl}
        onchange={(on) => onedit({ autoGainControl: on })}
      /><Slider
        label={t('stage.mic.channel')}
        min={1}
        max={8}
        step={1}
        value={mic.channel + 1}
        format={String}
        onchange={(v) => onedit({ channel: v - 1 })}
      />
    </details>{/if}
</section>

<style>
  section {
    padding: 6px 0 18px;
    display: grid;
    gap: 10px;
  }
  section:not(:first-of-type) {
    border-top: 1px solid var(--line);
    padding-top: 14px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
  }
  header h3 {
    flex: 1;
  }
  p {
    font-size: var(--t-sm);
  }
  .bad {
    color: var(--bad);
  }
  .dev {
    display: grid;
    gap: 6px;
    font-weight: 700;
    font-size: var(--t-sm);
  }
  select {
    width: 100%;
    height: var(--ctl);
    padding: 0 14px;
    border: 0;
    border-radius: var(--radius);
    background: var(--fill);
    font-weight: 500;
  }
  summary {
    width: fit-content;
    min-height: var(--ctl);
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 700;
    font-size: var(--t-sm);
    cursor: pointer;
    color: var(--ink-2);
  }
  summary:hover {
    color: var(--ink);
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary :global(svg) {
    transition: transform 0.18s;
  }
  details[open] summary :global(svg) {
    transform: rotate(180deg);
  }
  select::picker-icon {
    display: block;
    content: '▾';
    font-size: var(--t);
    color: var(--ink-2);
  }
</style>
