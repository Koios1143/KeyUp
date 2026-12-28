import { api, getToken } from '../api';
import type { UiPrefs } from '../api/types';
import { guess, words } from '../i18n/state.svelte';
import { rubyLangs } from '../ui/reading';
import type { Motion } from '../ui/motion';
import { singerColors } from '@/stage/render/colors';

export const THEMES: Record<string, { colors: string[] }> = {
  mono: { colors: ['#ffffff', '#9ccaff', '#ffc9d6', '#ffd99c', '#ffffff'] },
  ice: { colors: ['#8fd0ff', '#ffb8cb', '#b9f0d8', '#ffe0a3', '#dfe6ff'] },
  rose: { colors: ['#ff9db0', '#a9d8ff', '#ffe0a3', '#c6f0c8', '#ffdcc0'] },
  amber: { colors: ['#ffcb7d', '#a8e3d8', '#ffb3b3', '#b9ccff', '#fff0d2'] },
  mint: { colors: ['#8fe8c6', '#ffc3a0', '#a9c8ff', '#ffe08f', '#e2fff3'] },
};
export const DEFAULT_PREFS: UiPrefs = {
  theme: {
    preset: 'mono',
    colors: THEMES.mono.colors,
    glass_opacity: 0.54,
    glass_blur_px: 34,
    radius_px: 10,
    font: 'noto-sans',
    density: 'normal',
    reduce_motion: false,
    song_row: 'tinted',
  },
  pitch: {
    style: 'line',
    height: 0.27,
    show_tail: true,
    show_grid: false,
    show_start: false,
    show_judge: true,
    seconds_ahead: 6,
    technique_style: 'color',
    technique_side: 'left',
    show_techniques: true,
    show_technique_count: false,
  },
  lyrics: {
    layout: 'karaoke',
    scale: 1,
    ruby: ['ja'],
    chinese_reading: 'zhuyin',
    roman: false,
    translation: 'zh-Hant',
    outline: 0,
    idle_opacity: 0.6,
  },
  stage: { backdrop: 'video', dim: 0.35, items: [], clean_video: true, subtitles: 'keep' },
  confirm_first: false,
  language: null,
  skin: null,
};
const dark = (hex: string) => {
  const n = parseInt(hex.slice(1), 16);
  return 0.299 * (n >> 16) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255) < 120;
};

/**
 * Interface customization. Call `prefs.save()` after changing `prefs.ui`; stored locally when
 * signed out.
 */
class Prefs {
  ui = $state<UiPrefs>(structuredClone(DEFAULT_PREFS));
  private timer?: ReturnType<typeof setTimeout>;
  private sheet?: CSSStyleSheet;
  /** Appearance with the skin layered on; set where `skin.svelte.ts` uses it. */
  shown?: () => UiPrefs;
  constructor() {
    try {
      const s = localStorage.getItem('kara_ui');
      this.ui = local(merge(DEFAULT_PREFS, s ? JSON.parse(s) : {}));
    } catch {
      /* Use the default */
    }
  }
  /**
   * Switch to the account's settings. When the account has never chosen a language, keep the one
   * chosen on this device.
   */
  replace(ui: UiPrefs) {
    this.ui = local(merge(DEFAULT_PREFS, { ...ui, language: ui.language ?? this.ui.language }));
    this.apply();
  }
  /**
   * Choose the interface language. Simplified Chinese readings use Pinyin and Traditional Chinese
   * uses Zhuyin; each can still be changed afterwards.
   */
  setLanguage(v: UiPrefs['language']) {
    this.ui.language = v;
    const l = v ?? guess(navigator.languages);
    if (l.startsWith('zh')) this.ui.lyrics.chinese_reading = l === 'zh-Hans' ? 'pinyin' : 'zhuyin';
    this.save();
  }
  /**
   * Write to CSS variables. `ui` is the appearance with the skin layered on. They go in a
   * stylesheet rather than the style of `<html>` so skin CSS can change them; dialogs and
   * notifications get another copy the skin cannot reach.
   */
  apply(ui: UiPrefs = this.shown?.() ?? this.ui) {
    void words.use(this.ui.language);
    const r = document.documentElement,
      own = this.ui.theme;
    this.sheet ??=
      document.adoptedStyleSheets[document.adoptedStyleSheets.push(new CSSStyleSheet()) - 1];
    const size = { compact: '.92', normal: '1', large: '1.35' }[ui.theme.density];
    this.sheet.replaceSync(
      `@layer app{:root{${vars(ui.theme)};--scale:${size};--safe-scale:${size} !important}dialog,[popover],[data-safe]{${vars(own)}}}`,
    );
    r.classList.toggle('reduce-motion', this.motion === 'off');
    r.classList.toggle('calm-motion', this.motion === 'calm');
  }
  /** Motion. Old data has only reduce_motion. */
  get motion(): Motion {
    const th = this.ui.theme;
    return th.reduce_motion ? 'off' : (th.motion ?? 'full');
  }
  setMotion(v: Motion) {
    this.ui.theme.motion = v;
    this.ui.theme.reduce_motion = v === 'off';
    this.save();
  }
  save() {
    this.apply();
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      const ui = $state.snapshot(this.ui);
      try {
        localStorage.setItem('kara_ui', JSON.stringify(ui));
      } catch {
        /* Ignore */
      }
      if (getToken()) api.patchMe({ ui }).catch(() => {});
    }, 400);
  }
  /**
   * Restore the appearance. Request confirmation, language and the chosen skin do not belong here
   * and stay as they are.
   */
  reset() {
    this.ui = {
      ...structuredClone(DEFAULT_PREFS),
      confirm_first: this.ui.confirm_first,
      language: this.ui.language,
      skin: this.ui.skin,
    };
    this.save();
  }
}
/** CSS variables for colors, glass and corner radius. */
function vars(th: UiPrefs['theme']): string {
  // Colors for the 5th to 8th singers in a relay are derived from the theme. With several people, a
  // first color that is too white is replaced, same as on the stage
  const more = singerColors(th.colors, 2),
    all = [
      ...['a', 'b', 'c', 'd', 'all'].map((k, i) => [k, th.colors[i] ?? '#fff']),
      ...(['e', 'f', 'g', 'h'] as const).map((k) => [k, more[k]]),
      ['first', more.a],
      ['on-accent', dark(th.colors[0] ?? '#ffffff') ? '#fff' : '#0b0b0d'],
      ['glass-alpha', th.glass_opacity],
      ['glass-blur', `${th.glass_blur_px}px`],
      ['radius', `${th.radius_px}px`],
    ];
  return all.map(([k, v]) => `--${k}:${v}`).join(';');
}
/** When no language was ever chosen and the device is Simplified Chinese, readings use Pinyin. */
function local(ui: UiPrefs): UiPrefs {
  if (
    !ui.language &&
    ui.lyrics.chinese_reading === 'zhuyin' &&
    guess(globalThis.navigator?.languages ?? []) === 'zh-Hans'
  )
    ui.lyrics.chinese_reading = 'pinyin';
  return ui;
}
function merge(base: UiPrefs, over: Partial<UiPrefs>): UiPrefs {
  return {
    theme: { ...base.theme, ...over.theme },
    pitch: { ...base.pitch, ...over.pitch },
    lyrics: {
      ...base.lyrics,
      ...over.lyrics,
      ruby: rubyLangs(over.lyrics?.ruby) ?? [...base.lyrics.ruby],
    },
    stage: { ...base.stage, ...over.stage },
    confirm_first: over.confirm_first ?? base.confirm_first,
    language: over.language ?? base.language,
    skin: over.skin ?? null,
  };
}
export const prefs = new Prefs();
