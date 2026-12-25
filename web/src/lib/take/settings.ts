/** 匯出畫面的選擇：影片外觀、音量，和每個人的聲音。記在這台裝置。 */
import type { TakeFormat } from '@/lib/api/types/TakeFormat';
import type { Take } from '@/lib/api/types/Take';
import type { TakeMix } from '@/lib/api/types/TakeMix';
import { PRESETS, presetFx, type BuiltIn } from '@/lib/ui/voice-fx/fx';
import { fromDb } from './envelope';
import type { Res } from './timing';

export type Look = { shape: 'wide' | 'tall'; /** 歌手卡片 */ card: boolean; /** 音高線 */ lane: boolean; /** 分數 */ score: boolean; /** 結尾成績 */ end: boolean; res: Res; fps: 30 | 60 };
/** 音量都是倍率；`fill` 是沒有錄音的句子用原唱補上。 */
export type Levels = { instrumental: number; backing: number; lead: number; fill: boolean };
/** `level` 1 是伺服器建議的音量（`gain_db`）。`delay` 正值讓歌聲晚一點，毫秒。 */
export type VoiceSet = { level: number; mute: boolean; delay: number; fx: 'same' | BuiltIn };
export type Choices = { look: Look; levels: Levels; voices: Record<string, VoiceSet> };

export const DEFAULT_LOOK: Look = { shape: 'wide', card: true, lane: false, score: false, end: true, res: 1080, fps: 30 };
export const DEFAULT_LEVELS: Levels = { instrumental: 0.8, backing: 0.5, lead: 0, fill: true };
export const DEFAULT_VOICE: VoiceSet = { level: 1, mute: false, delay: 0, fx: 'same' };
export const MAX_LEVEL = 1.5, MAX_VOICE = 2, MAX_DELAY = 500;

const num = (v: unknown, d: number, a: number, z: number) => (typeof v === 'number' && Number.isFinite(v) ? Math.max(a, Math.min(z, v)) : d), flag = (v: unknown, d: boolean) => (typeof v === 'boolean' ? v : d), one = <T,>(v: unknown, list: readonly T[], d: T) => (list.includes(v as T) ? (v as T) : d);
type Loose<T> = { [K in keyof T]?: unknown } | null | undefined;
export const cleanLook = (x: Loose<Look>, d = DEFAULT_LOOK): Look => ({ shape: one(x?.shape, ['wide', 'tall'] as const, d.shape), card: flag(x?.card, d.card), lane: flag(x?.lane, d.lane), score: flag(x?.score, d.score), end: flag(x?.end, d.end), res: one(x?.res, [1080, 720] as const, d.res), fps: one(x?.fps, [30, 60] as const, d.fps) });
export const cleanLevels = (x: Loose<Levels>): Levels => { const d = DEFAULT_LEVELS; return { instrumental: num(x?.instrumental, d.instrumental, 0, MAX_LEVEL), backing: num(x?.backing, d.backing, 0, MAX_LEVEL), lead: num(x?.lead, d.lead, 0, MAX_LEVEL), fill: flag(x?.fill, d.fill) }; };
export const cleanVoice = (x: Loose<VoiceSet>): VoiceSet => ({ level: num(x?.level, 1, 0, MAX_VOICE), mute: flag(x?.mute, false), delay: Math.round(num(x?.delay, 0, -MAX_DELAY, MAX_DELAY)), fx: one(x?.fx, ['same', ...PRESETS] as const, 'same') });

const KEY = 'kara_export', TAKES = 'kara_export_takes', KEEP = 20;
type Saved = { id: string; voices: Record<string, VoiceSet> }[];
const read = (k: string): unknown => { try { return JSON.parse(localStorage.getItem(k) ?? 'null'); } catch { return null; } }, write = (k: string, v: unknown) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* 私密瀏覽或空間不足 */ } };
const takes = (): Saved => { const x = read(TAKES); return Array.isArray(x) ? x.filter((y) => typeof y?.id === 'string' && y.voices && typeof y.voices === 'object') : []; };
export function defaults(take: Pick<Take, 'voices'>, tall = false): Choices { return { look: { ...DEFAULT_LOOK, shape: tall ? 'tall' : 'wide' }, levels: { ...DEFAULT_LEVELS }, voices: Object.fromEntries(take.voices.map((v) => [v.performance_id, { ...DEFAULT_VOICE }])) }; }
/** 外觀與伴奏的音量每次都沿用；每個人的調整只屬於那一次演唱。 */
export function restore(take: Pick<Take, 'id' | 'voices'>, tall = false): Choices {
  const g = read(KEY) as { look?: Loose<Look>; levels?: Loose<Levels> } | null, own = takes().find((x) => x.id === take.id)?.voices ?? {}, d = defaults(take, tall);
  return { look: cleanLook(g?.look, d.look), levels: cleanLevels(g?.levels), voices: Object.fromEntries(take.voices.map((v) => [v.performance_id, cleanVoice(own[v.performance_id])])) };
}
export function remember(take: Pick<Take, 'id'>, c: Choices) {
  write(KEY, { look: c.look, levels: c.levels }); const rest = takes().filter((x) => x.id !== take.id), changed = Object.values(c.voices).some((v) => JSON.stringify(cleanVoice(v)) !== JSON.stringify(DEFAULT_VOICE)); write(TAKES, (changed ? [{ id: take.id, voices: c.voices }, ...rest] : rest).slice(0, KEEP));
}
export const fxOf = (v: VoiceSet) => (v.fx === 'same' ? null : presetFx(v.fx));
export function toMix(take: Pick<Take, 'voices' | 'fill'>, c: Choices, format: TakeFormat): TakeMix {
  return { instrumental: c.levels.instrumental, backing: c.levels.backing, lead: c.levels.lead, fill: c.levels.fill && take.fill.length > 0, format, voices: take.voices.map((v) => { const s = c.voices[v.performance_id] ?? DEFAULT_VOICE; return { performance_id: v.performance_id, gain: s.mute ? 0 : s.level * fromDb(v.gain_db), delay_ms: s.delay, fx: fxOf(s) }; }) };
}
