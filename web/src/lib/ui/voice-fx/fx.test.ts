import { describe, expect, it } from 'vitest';
import type { VoiceFx } from '@/lib/api/types';
import rust from '../../../../../crates/kara-core/src/fx.rs?raw';
import { FX_FEATURES, presetFx, PRESETS } from './fx';

const snake = (s: string) => s.replace(/(?<!^)([A-Z])/g, '_$1').toLowerCase();
const fields = (s: string) =>
  Object.fromEntries(
    [...s.matchAll(/(\w+): (?:(-?[\d.]+)|(true|false)|\w+Kind::(\w+))/g)].map(([, k, n, b, e]) => [
      k,
      n !== undefined ? Number(n) : b ? b === 'true' : snake(e),
    ]),
  ) as Partial<VoiceFx>;
describe('voice fx presets', () => {
  const base = fields(/let b = VoiceFx \{([^}]*)\}/.exec(rust)![1]);
  it('reads the base from kara-core', () => {
    expect(Object.keys(base).length).toBe(16);
  });
  for (const p of PRESETS)
    it(`${p} matches kara-core`, () => {
      const name = p[0].toUpperCase() + p.slice(1),
        m = new RegExp(`Self::${name}(?: \\| Self::Custom)? => VoiceFx \\{([^}]*)\\}`).exec(rust);
      expect(m).toBeTruthy();
      expect(presetFx(p)).toEqual({ ...base, ...fields(m![1]), preset: p });
    });
  it('lists every preset and feature once', () => {
    expect(new Set(PRESETS).size).toBe(10);
    expect(new Set(FX_FEATURES).size).toBe(FX_FEATURES.length);
  });
});
