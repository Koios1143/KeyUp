import type { UiPrefs } from '@/lib/api';
import { LYRIC_FONTS } from '@/lib/ui/lyricFont';
import { LOOKS } from '../songs/look';
import { rubyLangs } from '@/lib/ui/reading';

const HEX = /^#[0-9a-f]{6}$/i;
/** Value ranges match the kara-server checks or are narrower. */
export const LIMITS = {
  glass_opacity: [0.2, 0.95],
  glass_blur_px: [0, 60],
  radius_px: [0, 28],
  height: [0.12, 0.45],
  seconds_ahead: [3, 12],
  scale: [0.6, 1.8],
  outline: [0, 6],
  idle_opacity: [0.25, 1],
  dim: [0, 0.85],
} as const;
const ENUMS: Record<string, readonly string[]> = {
  font: LYRIC_FONTS,
  density: ['compact', 'normal', 'large'],
  song_row: LOOKS,
  style: ['line', 'curve', 'dots', 'bars', 'off'],
  layout: ['karaoke', 'scroll', 'on_pitch'],
  chinese_reading: ['zhuyin', 'pinyin'],
  technique_style: ['line', 'color', 'badge'],
  technique_side: ['left', 'right'],
  backdrop: ['video', 'cover', 'color', 'black'],
};
export const isDark = (hex: string) => {
  const n = parseInt(hex.slice(1), 16);
  return 0.299 * (n >> 16) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255) < 120;
};

export const exportTheme = (ui: UiPrefs, name: string) =>
  JSON.stringify(
    {
      format: 'karaoke-theme',
      version: 1,
      name,
      ui: { ...ui, stage: { backdrop: ui.stage.backdrop, dim: ui.stage.dim } },
    },
    null,
    2,
  );
/**
 * Read a theme file. Unknown or out-of-range values are ignored and `base` is kept; returns null if
 * the whole file is wrong.
 */
export function importTheme(text: string, base: UiPrefs): { name: string; ui: UiPrefs } | null {
  let d: { format?: unknown; name?: unknown; ui?: Record<string, Record<string, unknown>> };
  try {
    d = JSON.parse(text);
  } catch {
    return null;
  }
  if (d?.format !== 'karaoke-theme' || typeof d.ui !== 'object' || !d.ui) return null;
  const ui = structuredClone(base) as unknown as Record<string, Record<string, unknown>>;
  for (const group of ['theme', 'pitch', 'lyrics', 'stage'])
    for (const [k, v] of Object.entries(d.ui[group] ?? {})) {
      const old = ui[group][k],
        lim = LIMITS[k as keyof typeof LIMITS];
      if (k === 'colors') {
        if (
          Array.isArray(v) &&
          v.length === 5 &&
          v.every((c) => typeof c === 'string' && HEX.test(c))
        )
          ui[group][k] = v;
      } else if (lim) {
        if (typeof v === 'number' && Number.isFinite(v))
          ui[group][k] = Math.min(lim[1], Math.max(lim[0], v));
      } else if (ENUMS[k]) {
        if (ENUMS[k].includes(v as string)) ui[group][k] = v;
      } else if (k === 'ruby') ui[group][k] = rubyLangs(v) ?? old;
      else if (k === 'translation') {
        if (v === null || v === 'zh-Hant') ui[group][k] = v;
      } else if (typeof old === 'boolean') {
        if (typeof v === 'boolean') ui[group][k] = v;
      } else if (k === 'preset' && typeof v === 'string') ui[group][k] = v.slice(0, 40);
    }
  return {
    name: typeof d.name === 'string' ? d.name.slice(0, 40) : '',
    ui: ui as unknown as UiPrefs,
  };
}
