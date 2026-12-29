import type { AppSettings, HardwareInfo, ModelBlock, ModelPreset } from '@/lib/api';
import { t } from '@/lib/i18n';

const gb = (mb: number) => {
  const n = mb / 1024;
  return n < 10 ? n.toFixed(1) : String(Math.round(n));
};
/** Why it cannot be selected. */
export const blockText = (b: ModelBlock): string =>
  b.type === 'vram' || b.type === 'ram'
    ? t(`settings.models.block.${b.type}`, { need: gb(b.need_mb), have: gb(b.have_mb) })
    : b.type === 'threads'
      ? t('settings.models.block.threads', { need: b.need, have: b.have })
      : t(`settings.models.block.${b.type}`);
/** Preset description. CPU-only has no model that splits lead and backing vocals. */
export const presetHint = (p: ModelPreset) =>
  t(`settings.models.${p.id}.h`) +
  (p.split_backing ? '' : t('settings.models.no_split')) +
  (p.tier === 'light' ? t('settings.models.on_cpu') : '');
type Picks = Pick<AppSettings['models'], 'tier' | 'overrides' | 'split_backing'>;
/**
 * The settings to save when choosing a preset. A tier equal to the automatic choice is saved as
 * `auto`, so it adjusts when the hardware changes.
 */
export const picks = (p: ModelPreset, hw: HardwareInfo | null): Picks => ({
  tier: p.tier === hw?.recommended_tier && p.recommended ? 'auto' : p.tier,
  overrides: p.overrides,
  split_backing: p.split_backing,
});
/**
 * Settings update by merging, so previously specified tasks that the preset does not have must be
 * cleared.
 */
export const patchOf = (p: Picks, now: AppSettings['models']['overrides']) => ({
  ...p,
  overrides: {
    ...Object.fromEntries(Object.keys(now).map((k) => [k, null])),
    ...p.overrides,
  } as unknown as Record<string, string>,
});
/** GPU memory that models can use, in MB: an NVIDIA card, or the share of a Mac's memory. */
export const gpuMemory = (hw: HardwareInfo | null) =>
  Math.max(0, ...(hw?.gpus ?? []).filter((g) => g.cuda || g.mps).map((g) => g.vram_total_mb));
/** GPU memory required and how much this computer has. Null when running on the CPU. */
export const vramLine = (mb: number, hw: HardwareInfo | null) => {
  const have = gpuMemory(hw);
  return mb && have ? t('settings.models.vram_line', { need: gb(mb), have: gb(have) }) : null;
};
