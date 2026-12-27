<script lang="ts">
  import { Trash2 } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import type { MicConfig, MonitorMode, Profile, VoiceFx } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { FX_FEATURES, fullFx } from '@/lib/ui/voice-fx/fx';
  import VoiceFxPanel from '@/lib/ui/voice-fx/VoiceFxPanel.svelte';
  import { WEB_FX } from '@/stage/engine/voice';
  import { devices } from './devices.svelte';
  import Meter from './Meter.svelte';
  import Pick from './Pick.svelte';
  import { label } from './sections';
  let {
    mic,
    people,
    monitor,
    first = false,
    onsave,
    onremove,
  }: {
    mic: MicConfig;
    people: Profile[];
    monitor: MonitorMode;
    /** Scroll to the first one when searching for "microphone effects" */
    first?: boolean;
    onsave: (p: Partial<MicConfig>) => void;
    onremove: () => void;
  } = $props();
  const dev = $derived(devices.inputs.find((d) => d.id === mic.device_id)),
    web = $derived(
      mic.enabled && devices.access === 'granted' ? devices.webId(mic.device_id) : null,
    );
  const opts = $derived([
    ...devices.inputs.map((d) => ({
      value: d.id,
      label: d.host ? `${d.name}${t('common.sep.open')}${d.host}${t('common.sep.close')}` : d.name,
    })),
    ...(dev ? [] : [{ value: mic.device_id, label: `${mic.label}${t('settings.audio.missing')}` }]),
  ]);
  // The panel sends more than ten updates per second while dragging; write to settings only after a
  // 0.3 second pause.
  let next: VoiceFx | null = null,
    timer: ReturnType<typeof setTimeout> | undefined;
  const flush = () => {
    clearTimeout(timer);
    if (next) onsave({ fx: next });
    next = null;
  };
  function onfx(fx: VoiceFx) {
    next = fx;
    clearTimeout(timer);
    timer = setTimeout(flush, 300);
  }
  onDestroy(flush);
</script>

<article class={{ off: !mic.enabled }}>
  <header>
    <input
      class="name"
      value={mic.label}
      maxlength={24}
      aria-label={t('settings.audio.name')}
      onchange={(e) => {
        const v = e.currentTarget.value.trim();
        if (v) onsave({ label: v });
        else e.currentTarget.value = mic.label;
      }}
    />
    <label class="en">
      <input
        type="checkbox"
        checked={mic.enabled}
        onchange={(e) => onsave({ enabled: e.currentTarget.checked })}
      />{t('settings.audio.enabled')}
    </label><IconButton
      label="{t('settings.audio.remove')}{t('common.sep.colon')}{mic.label}"
      onclick={onremove}
    >
      <Trash2 size={20} />
    </IconButton>
  </header>
  {#if web}{#key web}<Meter
        device={web}
        gain={mic.gain_db}
      />{/key}{:else if mic.enabled && devices.native}<p class="dim">
      {t('settings.audio.no_level')}
    </p>{/if}
  <div class="grid">
    <div>
      <span>{t('settings.audio.device')}</span><Pick
        label={t('settings.audio.device')}
        value={mic.device_id}
        options={opts}
        onchange={(v) => onsave({ device_id: v, channel: 0 })}
      />{#if (dev?.channels ?? 1) > 1}<Pick
          label={t('settings.audio.channel')}
          value={String(mic.channel)}
          options={Array.from({ length: dev!.channels }, (_, i) => ({
            value: String(i),
            label: t('settings.audio.channel_n', { n: i + 1 }),
          }))}
          onchange={(v) => onsave({ channel: Number(v) })}
        />{/if}
    </div>
    <div>
      <span>{t('settings.audio.owner')}</span><Pick
        label={t('settings.audio.owner')}
        value={mic.profile_id ?? ''}
        options={[
          { value: '', label: t('settings.audio.owner_any') },
          ...people.map((p) => ({ value: p.id, label: p.name })),
        ]}
        onchange={(v) => onsave({ profile_id: v || null })}
      />
    </div>
    <Slider
      label={t('settings.audio.gain')}
      min={-24}
      max={24}
      step={1}
      value={mic.gain_db}
      format={(v) => `${v > 0 ? '+' : ''}${v} dB`}
      onchange={(v) => onsave({ gain_db: v })}
    />
  </div>
  {#if mic.enabled}<section id={first ? 's-fx' : undefined}>
      <h4>{label('fx')}</h4>
      <VoiceFxPanel
        value={fullFx(mic.fx)}
        {monitor}
        available={devices.native ? FX_FEATURES : WEB_FX}
        onchange={onfx}
      />
    </section>{/if}
</article>

<style>
  article {
    display: grid;
    gap: 14px;
    padding: 16px 0 20px;
  }
  article + :global(article) {
    border-top: 1px solid var(--line);
  }
  .off .grid {
    opacity: 0.5;
  }
  p {
    font-size: var(--t-xs);
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .name {
    flex: 1;
    min-height: var(--ctl);
    border: 0;
    border-bottom: 1px solid transparent;
    background: none;
    font-weight: 700;
    font-size: var(--t-lg);
    padding: 0;
  }
  .name:hover {
    border-color: var(--line);
  }
  .name:focus {
    outline: 0;
    border-color: #fff;
  }
  .en {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    font-weight: 700;
    font-size: var(--t-sm);
    cursor: pointer;
  }
  .en input {
    width: 20px;
    height: 20px;
    margin: 0;
    accent-color: var(--accent);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 32px;
    align-items: start;
  }
  .grid > div {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 8px;
  }
  .grid span {
    width: 100%;
    font-weight: 700;
    font-size: var(--t-sm);
  }
  .grid > div > :global(.p) {
    width: auto;
  }
  section {
    margin-top: 6px;
  }
  h4 {
    font-size: var(--t-sm);
    margin-bottom: 8px;
  }
  @media (max-width: 759px) {
    .grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
