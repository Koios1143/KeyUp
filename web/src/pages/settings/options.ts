import type { AppSettings, HardwareInfo, ModelBlock, ModelPreset } from '@/lib/api';
import { t } from '@/lib/i18n';

const gb = (mb: number) => {
  const n = mb / 1024;
  return n < 10 ? n.toFixed(1) : String(Math.round(n));
};
/** 不能選的原因。 */
export const blockText = (b: ModelBlock): string =>
  b.type === 'vram' || b.type === 'ram'
    ? t(`settings.models.block.${b.type}`, { need: gb(b.need_mb), have: gb(b.have_mb) })
    : b.type === 'threads'
      ? t('settings.models.block.threads', { need: b.need, have: b.have })
      : t(`settings.models.block.${b.type}`);
/** 預設的說明。只用處理器時沒有拆開主唱與和聲的模型。 */
export const presetHint = (p: ModelPreset) =>
  t(`settings.models.${p.id}.h`) +
  (p.split_backing ? '' : t('settings.models.no_split')) +
  (p.tier === 'light' ? t('settings.models.on_cpu') : '');
type Picks = Pick<AppSettings['models'], 'tier' | 'overrides' | 'split_backing'>;
/** 選用預設時要存的設定。和自動選擇相同的等級存成 `auto`，換了硬體會跟著調整。 */
export const picks = (p: ModelPreset, hw: HardwareInfo | null): Picks => ({
  tier: p.tier === hw?.recommended_tier && p.recommended ? 'auto' : p.tier,
  overrides: p.overrides,
  split_backing: p.split_backing,
});
/** 設定用合併的方式更新，原本指定過、預設沒有的工作要清掉。 */
export const patchOf = (p: Picks, now: AppSettings['models']['overrides']) => ({
  ...p,
  overrides: {
    ...Object.fromEntries(Object.keys(now).map((k) => [k, null])),
    ...p.overrides,
  } as unknown as Record<string, string>,
});
/** 顯示卡記憶體的需求與這台有多少。用處理器執行時是 null。 */
export const vramLine = (mb: number, hw: HardwareInfo | null) => {
  const have = Math.max(0, ...(hw?.gpus ?? []).filter((g) => g.cuda).map((g) => g.vram_total_mb));
  return mb && have ? t('settings.models.vram_line', { need: gb(mb), have: gb(have) }) : null;
};
