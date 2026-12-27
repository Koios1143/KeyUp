<script lang="ts">
  import { ChevronRight, Download, Upload } from '@lucide/svelte';
  import { go } from '@/app/router.svelte';
  import type { UiPrefs } from '@/lib/api';
  import { LANGUAGES, t, type Key } from '@/lib/i18n';
  import SkinNote from '@/lib/skin/Note.svelte';
  import { prefs, THEMES } from '@/lib/state/prefs.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { LYRIC_FONTS } from '@/lib/ui/lyricFont';
  import ReadingLangs from '@/lib/ui/ReadingLangs.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Backgrounds from './Backgrounds.svelte';
  import Pick from './Pick.svelte';
  import RowStyle from './RowStyle.svelte';
  import Row from './Row.svelte';
  import type { Motion } from '@/lib/ui/motion';
  import { label, type ItemId } from './sections';
  import StageLayout from './StageLayout.svelte';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import { exportTheme, importTheme, isDark, LIMITS } from './theme';

  const ui = $derived(prefs.ui),
    PARTS = ['a', 'b', 'c', 'd', 'all'] as const,
    pct = (v: number) => t('settings.look.percent', { n: Math.round(v * 100) });
  let file = $state<HTMLInputElement>();
  const undoable = (text: string, change: () => void) => {
    const old = $state.snapshot(prefs.ui) as UiPrefs;
    change();
    prefs.save();
    toast(text, 'info', {
      label: t('settings.undo'),
      run: () => {
        prefs.ui = old;
        prefs.save();
      },
    });
  };
  function theme(id: string) {
    prefs.ui.theme.preset = id;
    prefs.ui.theme.colors = [...THEMES[id].colors];
    prefs.save();
  }
  function color(i: number, v: string) {
    prefs.ui.theme.colors[i] = v;
    prefs.ui.theme.preset = 'custom';
    prefs.save();
  }
  function save() {
    const name = THEMES[ui.theme.preset]
        ? t(`settings.look.${ui.theme.preset}` as Key)
        : t('settings.look.custom'),
      a = document.createElement('a');
    a.href = URL.createObjectURL(
      new Blob([exportTheme($state.snapshot(prefs.ui) as UiPrefs, name)], {
        type: 'application/json',
      }),
    );
    a.download = `karaoke-theme-${ui.theme.preset}.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  async function load(f?: File) {
    if (!f) return;
    const r =
      f.size < 200_000 ? importTheme(await f.text(), $state.snapshot(prefs.ui) as UiPrefs) : null;
    if (file) file.value = '';
    if (r)
      undoable(t('settings.look.imported', { name: r.name || f.name }), () => {
        prefs.ui = r.ui;
      });
    else toast(t('settings.look.import_bad'), 'bad');
  }
</script>

{#snippet range(
  id: ItemId,
  value: number,
  lim: readonly [number, number],
  step: number,
  format: (v: number) => string,
  set: (v: number) => void,
  done: () => void = () => prefs.save(),
)}
  <Row {id}>
    <div class="s">
      <Slider
        label={label(id)}
        hideLabel
        min={lim[0]}
        max={lim[1]}
        {step}
        {value}
        {format}
        oninput={(v) => {
          set(v);
          done();
        }}
      />
    </div>
  </Row>
{/snippet}
{#snippet pick(
  id: ItemId,
  value: string,
  options: { value: string; label: string }[],
  set: (v: string) => void,
)}<Row {id} stack>
    <Segmented
      label={label(id)}
      {value}
      {options}
      onchange={(v) => {
        set(v);
        prefs.save();
      }}
    />
  </Row>{/snippet}

<p class="dim where">
  {session.me && (!session.isGuest || session.isPending)
    ? t('settings.look.synced')
    : t('settings.look.local')}
</p>
<Row id="skin">
  <Button onclick={() => go('/settings/skins')}>
    <span class="cut">{skin.current?.name ?? 'KeyUp'}</span><ChevronRight size={18} />
  </Button>
</Row>
{#if Object.keys(skin.look.draw.sounds).length}{@render range(
    'skin_volume',
    sound.volume,
    [0, 1],
    0.05,
    (v) => (v ? pct(v) : t('skin.volume_off')),
    (v) => sound.setVolume(v),
    () => {},
  )}{/if}
<SkinNote parts={['colors', 'song_row', 'lyric_font', 'lyrics', 'pitch', 'stage_backgrounds']} />
<Row id="language">
  <Pick
    label={label('language')}
    value={ui.language ?? ''}
    options={[
      { value: '', label: t('settings.look.auto_language') },
      ...LANGUAGES.map((x) => ({ value: x.id, label: x.name })),
    ]}
    onchange={(v) => prefs.setLanguage((v || null) as UiPrefs['language'])}
  />
</Row>
<h3>{t('settings.look.theme_title')}</h3>
<Row id="preset" stack>
  <div class="themes" role="radiogroup" aria-label={label('preset')}>
    {#each Object.keys(THEMES) as id (id)}<label class={{ on: ui.theme.preset === id }}>
        <input
          class="sr"
          type="radio"
          name="theme"
          checked={ui.theme.preset === id}
          onchange={() => theme(id)}
        /><span class="sw">
          {#each THEMES[id].colors as c, i (i)}<i style:background={c}></i>{/each}
        </span>{t(`settings.look.${id}` as Key)}
      </label>{/each}
    {#if !THEMES[ui.theme.preset]}<label class="on">
        <input class="sr" type="radio" name="theme" checked /><span class="sw">
          {#each ui.theme.colors as c, i (i)}<i style:background={c}></i>{/each}
        </span>{t('settings.look.custom')}
      </label>{/if}
  </div>
</Row>
<Row id="colors" stack note={ui.theme.colors.some(isDark) ? t('settings.look.color_dark') : null}>
  <div class="colors">
    {#each PARTS as p, i (p)}<label>
        <input
          type="color"
          value={ui.theme.colors[i]}
          oninput={(e) => color(i, e.currentTarget.value)}
        /><span>{t(`settings.look.color_${p}`)}</span>
      </label>{/each}
  </div>
</Row>
{@render pick(
  'density',
  ui.theme.density,
  (['compact', 'normal', 'large'] as const).map((v) => ({
    value: v,
    label: t(`settings.look.density.${v}`),
  })),
  (v) => (prefs.ui.theme.density = v as UiPrefs['theme']['density']),
)}
{@render range(
  'glass_opacity',
  ui.theme.glass_opacity,
  LIMITS.glass_opacity,
  0.01,
  pct,
  (v) => (prefs.ui.theme.glass_opacity = v),
)}
{@render range(
  'glass_blur',
  ui.theme.glass_blur_px,
  LIMITS.glass_blur_px,
  1,
  (v) => t('settings.look.px', { n: v }),
  (v) => (prefs.ui.theme.glass_blur_px = v),
)}
{@render range(
  'radius',
  ui.theme.radius_px,
  LIMITS.radius_px,
  1,
  (v) => t('settings.look.px', { n: v }),
  (v) => (prefs.ui.theme.radius_px = v),
)}
{@render pick(
  'motion',
  prefs.motion,
  (['full', 'calm', 'off'] as const).map((v) => ({
    value: v,
    label: t(`settings.look.motion.${v}`),
  })),
  (v) => prefs.setMotion(v as Motion),
)}
<Row id="song_row" stack><RowStyle /></Row>

<h3>{t('settings.look.pitch_title')}</h3>
{@render pick(
  'pitch_style',
  ui.pitch.style,
  (['line', 'curve', 'dots', 'bars', 'off'] as const).map((v) => ({
    value: v,
    label: t(`settings.look.style.${v}`),
  })),
  (v) => (prefs.ui.pitch.style = v as UiPrefs['pitch']['style']),
)}
{#if ui.pitch.style !== 'off'}
  {@render range(
    'pitch_height',
    ui.pitch.height,
    LIMITS.height,
    0.01,
    pct,
    (v) => (prefs.ui.pitch.height = v),
  )}
  {@render range(
    'seconds_ahead',
    ui.pitch.seconds_ahead,
    LIMITS.seconds_ahead,
    0.5,
    (v) => t('settings.look.seconds', { n: v }),
    (v) => (prefs.ui.pitch.seconds_ahead = v),
  )}
  <Switch
    id="tail"
    checked={ui.pitch.show_tail}
    onchange={(v) => {
      prefs.ui.pitch.show_tail = v;
      prefs.save();
    }}
  />
  <Switch
    id="start_line"
    checked={ui.pitch.show_start}
    onchange={(v) => {
      prefs.ui.pitch.show_start = v;
      prefs.save();
    }}
  />
  <Switch
    id="grid"
    checked={ui.pitch.show_grid}
    onchange={(v) => {
      prefs.ui.pitch.show_grid = v;
      prefs.save();
    }}
  />
{/if}
<Switch
  id="judge"
  checked={ui.pitch.show_judge}
  onchange={(v) => {
    prefs.ui.pitch.show_judge = v;
    prefs.save();
  }}
/>
{#if ui.pitch.style !== 'off'}<Switch
    id="techniques"
    checked={ui.pitch.show_techniques}
    onchange={(v) => {
      prefs.ui.pitch.show_techniques = v;
      prefs.save();
    }}
  />{/if}
<Switch
  id="technique_count"
  checked={ui.pitch.show_technique_count}
  onchange={(v) => {
    prefs.ui.pitch.show_technique_count = v;
    prefs.save();
  }}
/>
{@render pick(
  'technique_style',
  ui.pitch.technique_style,
  (['color', 'line', 'badge'] as const).map((v) => ({
    value: v,
    label: t(`stage.look.technique_styles.${v}`),
  })),
  (v) => (prefs.ui.pitch.technique_style = v as UiPrefs['pitch']['technique_style']),
)}
{@render pick(
  'technique_side',
  ui.pitch.technique_side,
  (['left', 'right'] as const).map((v) => ({
    value: v,
    label: t(`stage.look.technique_sides.${v}`),
  })),
  (v) => (prefs.ui.pitch.technique_side = v as UiPrefs['pitch']['technique_side']),
)}

<h3>{t('settings.look.lyrics_title')}</h3>
{@render pick(
  'lyric_layout',
  ui.lyrics.layout,
  (['karaoke', 'scroll', 'on_pitch'] as const).map((v) => ({
    value: v,
    label: t(`settings.look.layout.${v}`),
  })),
  (v) => (prefs.ui.lyrics.layout = v as UiPrefs['lyrics']['layout']),
)}
{@render range(
  'lyric_scale',
  ui.lyrics.scale,
  LIMITS.scale,
  0.05,
  pct,
  (v) => (prefs.ui.lyrics.scale = v),
)}
{@render pick(
  'lyric_font',
  (LYRIC_FONTS as readonly string[]).includes(ui.theme.font) ? ui.theme.font : 'noto-sans',
  LYRIC_FONTS.map((v) => ({ value: v, label: t(`settings.look.font.${v}`) })),
  (v) => (prefs.ui.theme.font = v),
)}
<Row id="ruby" stack><ReadingLangs label={label('ruby')} /></Row>
{#if ui.lyrics.ruby.includes('zh')}{@render pick(
    'chinese_reading',
    ui.lyrics.chinese_reading,
    (['zhuyin', 'pinyin'] as const).map((v) => ({
      value: v,
      label: t(`settings.look.chinese.${v}`),
    })),
    (v) => (prefs.ui.lyrics.chinese_reading = v as UiPrefs['lyrics']['chinese_reading']),
  )}{/if}
<Switch
  id="roman"
  checked={ui.lyrics.roman}
  onchange={(v) => {
    prefs.ui.lyrics.roman = v;
    prefs.save();
  }}
/>
<Switch
  id="translation"
  checked={!!ui.lyrics.translation}
  onchange={(v) => {
    prefs.ui.lyrics.translation = v ? 'zh-Hant' : null;
    prefs.save();
  }}
/>
{@render range(
  'outline',
  ui.lyrics.outline,
  LIMITS.outline,
  0.5,
  (v) => (v ? t('settings.look.px', { n: v }) : t('settings.none')),
  (v) => (prefs.ui.lyrics.outline = v),
)}
{@render range(
  'idle_opacity',
  ui.lyrics.idle_opacity,
  LIMITS.idle_opacity,
  0.01,
  pct,
  (v) => (prefs.ui.lyrics.idle_opacity = v),
)}

<h3>{t('settings.look.stage_title')}</h3>
{@render pick(
  'backdrop',
  ui.stage.backdrop,
  (['video', 'cover', 'color', 'black'] as const).map((v) => ({
    value: v,
    label: t(`settings.look.backdrop.${v}`),
  })),
  (v) => (prefs.ui.stage.backdrop = v as UiPrefs['stage']['backdrop']),
)}
{#if ui.stage.backdrop === 'video'}{@render pick(
    'subtitles',
    ui.stage.subtitles,
    (['keep', 'dim', 'raise'] as const).map((v) => ({
      value: v,
      label: t(`stage.look.subtitle.${v}`),
    })),
    (v) => (prefs.ui.stage.subtitles = v as UiPrefs['stage']['subtitles']),
  )}{/if}
{#if ui.stage.backdrop !== 'black'}{@render range(
    'dim',
    ui.stage.dim,
    LIMITS.dim,
    0.01,
    pct,
    (v) => (prefs.ui.stage.dim = v),
  )}{/if}
<Switch
  id="clean_video"
  checked={ui.stage.clean_video}
  onchange={(v) => {
    prefs.ui.stage.clean_video = v;
    prefs.save();
  }}
/>
<StageLayout />
{#if session.isOwner && store.s}<Backgrounds />{/if}

<h3>{t('settings.look.file_title')}</h3>
<Row id="theme_file">
  <Button onclick={save}><Download size={18} />{t('settings.look.export')}</Button><Button
    onclick={() => file?.click()}
  >
    <Upload size={18} />{t('settings.look.import')}
  </Button><input
    bind:this={file}
    type="file"
    accept=".json,application/json"
    hidden
    onchange={(e) => load(e.currentTarget.files?.[0])}
  />
</Row>
{#if session.isOwner && store.s}<Row id="ui_default">
    <Button
      onclick={() =>
        store.save(
          { ui: $state.snapshot(prefs.ui) as UiPrefs },
          { undo: t('settings.look.default_set') },
        )}
    >
      {t('settings.look.default_do')}
    </Button>
  </Row>{/if}
<Row id="ui_reset">
  <Button
    variant="ghost"
    onclick={() => undoable(t('settings.look.reset_done'), () => prefs.reset())}
  >
    {t('settings.look.reset')}
  </Button>
</Row>

<style>
  .where {
    font-size: var(--t-sm);
    margin-bottom: 14px;
  }
  .s {
    width: min(calc(300px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
  .themes {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0 -10px;
  }
  .themes label {
    display: grid;
    gap: 8px;
    justify-items: center;
    padding: 10px;
    border-radius: 12px;
    cursor: pointer;
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
  }
  .themes label:hover {
    background: var(--fill);
  }
  .themes .on {
    background: var(--fill-2);
    color: var(--ink);
  }
  .themes label:has(:focus-visible) {
    outline: 2px solid #fff;
  }
  .sw {
    display: flex;
  }
  .sw i {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    margin-left: -8px;
    box-shadow: 0 0 0 2px var(--bg);
  }
  .sw i:first-child {
    margin: 0;
  }
  .colors {
    display: flex;
    flex-wrap: wrap;
    gap: 14px 22px;
  }
  .colors label {
    display: grid;
    gap: 6px;
    justify-items: center;
    font-size: var(--t-sm);
    cursor: pointer;
  }
  input[type='color'] {
    width: 52px;
    height: 44px;
    padding: 0;
    border: 0;
    border-radius: 10px;
    background: none;
    cursor: pointer;
    overflow: hidden;
  }
  input[type='color']::-webkit-color-swatch-wrapper {
    padding: 0;
  }
  input[type='color']::-webkit-color-swatch {
    border: 1px solid var(--line);
    border-radius: 10px;
  }
</style>
