import type { FxPreset, HarmonyKind, ReverbKind, VoiceFx } from '@/lib/api/types';

/** Adjustable effects. The interface hides what the playback environment cannot do. */
export type FxFeature =
  'reverb' | 'echo' | 'eq' | 'compressor' | 'deesser' | 'tune' | 'harmony' | 'voice';
export const FX_FEATURES: readonly FxFeature[] = [
  'reverb',
  'echo',
  'eq',
  'compressor',
  'deesser',
  'tune',
  'harmony',
  'voice',
];
export const REVERBS: readonly ReverbKind[] = ['plate', 'room', 'hall', 'spring'],
  HARMONIES: readonly HarmonyKind[] = ['off', 'double', 'upper', 'lower', 'both'];
export type BuiltIn = Exclude<FxPreset, 'custom'>;
export const PRESETS: readonly BuiltIn[] = [
  'off',
  'karaoke',
  'natural',
  'ballad',
  'rock',
  'concert',
  'studio',
  'vintage',
  'tune',
  'robot',
];
/** Presets built mainly on pitch correction or voice changing, not offered when unavailable. */
export const NEEDS: Partial<Record<BuiltIn, FxFeature>> = { tune: 'tune', robot: 'tune' };

const BASE: Omit<VoiceFx, 'preset'> = {
  reverb: 0,
  reverb_kind: 'plate',
  echo: 0,
  echo_ms: 260,
  echo_feedback: 0.3,
  echo_sync: false,
  bass_db: 0,
  mid_db: 0,
  treble_db: 0,
  compressor: 0.35,
  deesser: 0.2,
  tune: 0,
  harmony: 'off',
  harmony_level: 0.4,
  voice_shift: 0,
  voice_formant: 0,
};
/**
 * Values are the same as crates/kara-core/src/fx.rs; fx.test.ts compares against the source
 * directly.
 */
const DIFF: Record<BuiltIn, Partial<VoiceFx>> = {
  off: { compressor: 0, deesser: 0 },
  karaoke: {
    reverb: 0.22,
    echo: 0.24,
    echo_ms: 230,
    echo_feedback: 0.34,
    bass_db: -1,
    treble_db: 1.5,
    compressor: 0.5,
  },
  natural: { reverb: 0.14, reverb_kind: 'room' },
  ballad: { reverb: 0.4, reverb_kind: 'hall', echo: 0.1, echo_sync: true, treble_db: 1 },
  rock: {
    reverb: 0.12,
    echo: 0.14,
    echo_ms: 110,
    echo_feedback: 0.12,
    mid_db: 2.5,
    bass_db: -2,
    compressor: 0.7,
  },
  concert: { reverb: 0.5, reverb_kind: 'hall', echo: 0.18, echo_ms: 340, compressor: 0.5 },
  studio: {
    reverb: 0.12,
    treble_db: 2.5,
    bass_db: -2,
    compressor: 0.6,
    deesser: 0.4,
    harmony: 'double',
    harmony_level: 0.2,
  },
  vintage: {
    reverb: 0.3,
    reverb_kind: 'spring',
    echo: 0.3,
    echo_ms: 140,
    echo_feedback: 0.4,
    treble_db: -3,
  },
  tune: { tune: 0.9, reverb: 0.2, echo: 0.12, echo_sync: true, compressor: 0.6 },
  robot: { tune: 1, harmony: 'double', harmony_level: 0.6, voice_formant: -2, reverb: 0.15 },
};
export const presetFx = (p: FxPreset): VoiceFx => ({
  ...BASE,
  ...DIFF[p === 'custom' ? 'karaoke' : p],
  preset: p,
});
export const DEFAULT_FX: VoiceFx = presetFx('karaoke');
/** Fill in missing fields (old data or settings saved by another version). */
export const fullFx = (v: Partial<VoiceFx> | null | undefined): VoiceFx => ({
  ...DEFAULT_FX,
  ...v,
});
