import { expect, test } from 'vitest';
import { DEFAULT_PREFS as base } from '@/lib/state/prefs.svelte';
import { exportTheme, importTheme } from './theme';

test('匯出後可以載回', () => {
  const ui = structuredClone(base);
  ui.theme.colors = ['#112233', '#9ccaff', '#ffc9d6', '#ffd99c', '#ffffff'];
  ui.pitch.style = 'bars';
  ui.lyrics.roman = true;
  expect(importTheme(exportTheme(ui, '測試'), base)).toEqual({ name: '測試', ui });
});
test('忽略不合理的內容', () => {
  const r = importTheme(
    JSON.stringify({
      format: 'karaoke-theme',
      ui: {
        theme: { colors: ['red'], glass_blur_px: 9999, density: 'x', evil: 1 },
        stage: { items: 'x' },
      },
    }),
    base,
  )!;
  expect(r.ui.theme.colors).toEqual(base.theme.colors);
  expect(r.ui.theme.glass_blur_px).toBe(60);
  expect(r.ui.theme.density).toBe('normal');
  expect('evil' in r.ui.theme).toBe(false);
  expect(r.ui.stage.items).toEqual([]);
  expect(importTheme('{}', base)).toBeNull();
  expect(importTheme('x', base)).toBeNull();
});
