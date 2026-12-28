<script lang="ts">
  import { LayoutDashboard } from '@lucide/svelte';
  import type {
    Backdrop,
    LyricLayout,
    PitchStyle,
    TechniqueStyle,
    VideoSubtitles,
  } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import SkinNote from '@/lib/skin/Note.svelte';
  import { prefs, THEMES } from '@/lib/state/prefs.svelte';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import ReadingLangs from '@/lib/ui/ReadingLangs.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import TechniqueMark from '@/lib/ui/TechniqueMark.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { SHOWN } from '../chart/hits';
  import type { Stage } from '../stage.svelte';
  let { stage, onarrange }: { stage: Stage; onarrange: () => void } = $props();
  const ui = $derived(prefs.ui),
    save = () => prefs.save(),
    pct = (v: number) => `${Math.round(v * 100)}%`,
    LAYOUTS: LyricLayout[] = ['karaoke', 'scroll', 'on_pitch'],
    DROPS: Backdrop[] = ['video', 'cover', 'color', 'black'],
    SUBS: VideoSubtitles[] = ['keep', 'dim', 'raise'],
    MARKS: TechniqueStyle[] = ['color', 'line', 'badge'];
  const STYLES: [PitchStyle, string][] = [
    ['line', 'M4 24h24M34 15h22M62 9h18M86 19h28'],
    ['curve', 'M4 24h16c12 0 10-10 22-10h10c10 0 8-6 18-6 14 0 12 12 24 12h20'],
    [
      'dots',
      'M6 24h.01M17 24h.01M28 24h.01M40 14h.01M51 14h.01M64 8h.01M75 8h.01M88 19h.01M99 19h.01M110 19h.01',
    ],
    ['bars', 'M8 24h18M38 14h16M66 8h12M90 19h20'],
    ['off', 'M50 16h20'],
  ];
  const sec = (v: number) =>
    t('stage.seconds', {
      n: `${v > 0 ? '+' : v < 0 ? '−' : ''}${(Math.abs(v) / 1000).toFixed(1)}`,
    });
  const names = t as (k: string) => string;
</script>

<SkinNote parts={['colors', 'lyrics', 'pitch', 'stage_backgrounds']} />
<div class="g">
  <b>{t('stage.look.layout')}</b><Segmented
    label={t('stage.look.layout')}
    value={ui.lyrics.layout}
    options={LAYOUTS.map((value) => ({ value, label: t(`stage.look.layouts.${value}`) }))}
    onchange={(v) => {
      ui.lyrics.layout = v;
      save();
    }}
  />
</div>
{#if stage.prep?.lines.length}<div class="off">
    <b>{t('stage.look.offset')}<small>{t('stage.look.offset_hint')}</small></b><Stepper
      label={t('stage.look.offset')}
      value={stage.offset}
      min={-10000}
      max={10000}
      step={100}
      format={sec}
      onchange={(v) => stage.nudge(v - stage.offset)}
    />
  </div>{/if}
{#if stage.scored}<div class="g">
    <b>{t('stage.look.pitch')}</b>
    <div class="opts">
      {#each STYLES as [id, d] (id)}<button
          type="button"
          aria-pressed={ui.pitch.style === id}
          onclick={() => {
            ui.pitch.style = id;
            save();
          }}
        >
          <svg
            viewBox="0 0 120 32"
            fill="none"
            stroke="currentColor"
            stroke-linecap="round"
            stroke-width={id === 'bars' ? 9 : id === 'dots' ? 5 : 3.5}
            aria-hidden="true"
          >
            <path {d} />
          </svg>{t(`stage.look.styles.${id}`)}
        </button>{/each}
    </div>
  </div>{/if}
{#if stage.scored}<div class="g">
    <b>{t('stage.look.technique')}</b>
    <div class="opts three">
      {#each MARKS as id (id)}<button
          type="button"
          aria-pressed={ui.pitch.technique_style === id}
          onclick={() => {
            ui.pitch.technique_style = id;
            save();
          }}
        >
          <span class="mk">
            {#each SHOWN as k (k)}<TechniqueMark kind={k} look={id} />{/each}
          </span>{t(`stage.look.technique_styles.${id}`)}
        </button>{/each}
    </div>
  </div>
  <Toggle
    label={t('stage.look.techniques')}
    checked={ui.pitch.show_techniques}
    onchange={(on) => {
      ui.pitch.show_techniques = on;
      save();
    }}
  />
  <Toggle
    label={t('stage.look.technique_count')}
    checked={ui.pitch.show_technique_count}
    onchange={(on) => {
      ui.pitch.show_technique_count = on;
      save();
    }}
  />
  {#if ui.pitch.show_technique_count}<div class="g">
      <b>{t('stage.look.technique_side')}</b><Segmented
        label={t('stage.look.technique_side')}
        value={ui.pitch.technique_side}
        options={(['left', 'right'] as const).map((value) => ({
          value,
          label: t(`stage.look.technique_sides.${value}`),
        }))}
        onchange={(v) => {
          ui.pitch.technique_side = v;
          save();
        }}
      />
    </div>{/if}{/if}
<div class="g">
  <b>{t('stage.look.theme')}</b>
  <div class="opts">
    {#each Object.entries(THEMES) as [id, th] (id)}<button
        type="button"
        aria-pressed={ui.theme.preset === id}
        onclick={() => {
          ui.theme.preset = id;
          ui.theme.colors = [...th.colors];
          save();
        }}
      >
        <span class="sw">
          {#each th.colors.slice(0, 4) as c, i (i)}<i style:background={c}></i>{/each}
        </span>{names(`stage.look.themes.${id}`)}
      </button>{/each}
  </div>
</div>
<div class="g">
  <b>{t('stage.look.backdrop')}</b><Segmented
    label={t('stage.look.backdrop')}
    value={ui.stage.backdrop}
    options={DROPS.map((value) => ({ value, label: t(`stage.look.backdrops.${value}`) }))}
    onchange={(v) => {
      ui.stage.backdrop = v;
      save();
    }}
  />
</div>
{#if ui.stage.backdrop === 'video' && room.current?.song.video}<div class="g">
    <b>{t('stage.look.subtitles')}<small>{t('stage.look.subtitles_hint')}</small></b><Segmented
      label={t('stage.look.subtitles')}
      value={ui.stage.subtitles}
      options={SUBS.map((value) => ({ value, label: t(`stage.look.subtitle.${value}`) }))}
      onchange={(v) => {
        ui.stage.subtitles = v;
        save();
      }}
    />
  </div>{/if}
<Slider
  label={t('stage.look.size')}
  min={0.6}
  max={1.6}
  step={0.05}
  value={ui.lyrics.scale}
  format={pct}
  onchange={(v) => {
    ui.lyrics.scale = v;
    save();
  }}
/>
{#if stage.scored}<Slider
    label={t('stage.look.ahead')}
    min={3}
    max={12}
    step={0.5}
    value={ui.pitch.seconds_ahead}
    format={(v) => t('stage.seconds', { n: v })}
    oninput={(v) => {
      ui.pitch.seconds_ahead = v;
      save();
    }}
  />{/if}
<Slider
  label={t('stage.look.dim')}
  min={0}
  max={0.85}
  value={ui.stage.dim}
  format={pct}
  oninput={(v) => {
    ui.stage.dim = v;
    save();
  }}
/>
<div class="g"><b>{t('stage.look.ruby')}</b><ReadingLangs label={t('stage.look.ruby')} /></div>
<Toggle
  label={t('stage.look.roman')}
  checked={ui.lyrics.roman}
  onchange={(on) => {
    ui.lyrics.roman = on;
    save();
  }}
/>
<Toggle
  label={t('stage.look.translation')}
  checked={!!ui.lyrics.translation}
  onchange={(on) => {
    ui.lyrics.translation = on ? 'zh-Hant' : null;
    save();
  }}
/>
<Toggle
  label={t('stage.look.clean')}
  hint={t('stage.look.clean_hint')}
  checked={ui.stage.clean_video}
  onchange={(on) => {
    ui.stage.clean_video = on;
    save();
  }}
/>
<div class="end">
  <Button onclick={onarrange}><LayoutDashboard size={20} />{t('stage.look.arrange')}</Button>
</div>

<style>
  .off {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 18px;
  }
  small {
    display: block;
    font-weight: 500;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .g {
    display: grid;
    gap: 8px;
    margin-bottom: 18px;
    justify-items: start;
  }
  b {
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .opts {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 4px;
  }
  .three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .mk {
    display: flex;
    gap: 4px;
  }
  .mk > :global(svg) {
    width: 22px;
    height: 22px;
  }
  .end {
    padding-top: 12px;
  }
  button {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 6px;
    min-height: calc(62px * var(--scale));
    border-radius: var(--radius);
    font-size: var(--t-xs);
    font-weight: 700;
    color: var(--ink-2);
  }
  button:hover {
    background: var(--fill);
  }
  [aria-pressed='true'] {
    background: var(--fill-3);
    color: var(--ink);
  }
  svg {
    width: 62%;
  }
  .sw {
    display: flex;
    gap: 3px;
  }
  i {
    width: 11px;
    height: 22px;
    border-radius: 3px;
  }
</style>
