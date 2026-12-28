import { describe, expect, it } from 'vitest';
import type { Skin, UiPrefs } from '@/lib/api/types';
import { withField, plainName, lineRange } from '@/pages/skins/css';
import { DEFAULT_PREFS } from '../state/prefs.svelte';
import { bare, fileOf, fontOf, overlay, PARTS, partsOf, PLAIN } from './overlay';

const file = (path: string) => ({ path, bytes: 1, width: null, height: null, duration_ms: null });
const make = (o: Partial<Skin> = {}): Skin =>
  ({
    id: 'k1',
    name: '櫻',
    author: '',
    version: '',
    theme: { lyrics: {}, pitch: {} },
    files: [],
    css: false,
    bytes: 0,
    rev: '7' as never,
    updated_at: 0 as never,
    ...o,
  }) as Skin;
const ui = structuredClone(DEFAULT_PREFS) as UiPrefs;
const full = make({
  css: true,
  files: [
    'ranks/s.png',
    'judges/perfect.webp',
    'backgrounds/a.jpg',
    'backgrounds/b.jpg',
    'backgrounds/songs.jpg',
    'fonts/lyrics.woff2',
    'sounds/select.flac',
    'images/x.png',
  ].map(file) as never,
  theme: {
    colors: ['#111111', '#222222', '#333333', '#444444', '#555555'],
    radius_px: 2,
    song_row: 'number',
    lyrics: { layout: 'scroll', sung: '#ff0000', shadow: false },
    pitch: { style: 'dots', glow: false, perfect: '#00ff00' },
  } as never,
});

describe('overlay', () => {
  it('leaves everything alone without a skin', () => {
    const l = overlay(ui, null);
    expect(l).toEqual({ ...ui, draw: PLAIN });
  });
  it('an empty skin changes nothing', () =>
    expect(overlay(ui, make())).toEqual({ ...ui, draw: PLAIN }));
  it("never writes into the user's own prefs", () => {
    const before = structuredClone(ui);
    const l = overlay(ui, full);
    l.theme.colors[0] = '#abcdef';
    expect(ui).toEqual(before);
    expect(full.theme.colors![0]).toBe('#111111');
  });
  it('overlays what the skin has and keeps the rest', () => {
    const l = overlay(ui, full);
    expect(l.theme.radius_px).toBe(2);
    expect(l.theme.glass_opacity).toBe(ui.theme.glass_opacity);
    expect(l.lyrics.layout).toBe('scroll');
    expect(l.lyrics.scale).toBe(ui.lyrics.scale);
    expect(l.pitch.style).toBe('dots');
    expect(l.pitch.seconds_ahead).toBe(ui.pitch.seconds_ahead);
    expect(l.theme.font).toBe(fontOf(full));
    expect(l.draw.ranks).toEqual({ s: fileOf(full, 'ranks/s.png') });
    expect(l.draw.judges.great).toBeUndefined();
    expect(l.draw.judge.perfect).toBe('#00ff00');
    expect(l.draw.judge.great).toBe(PLAIN.judge.great);
    expect(l.draw.shadow).toBe(false);
    expect(l.draw.glow).toBe(false);
    expect(l.draw.stage).toHaveLength(2);
    expect(l.draw.list).toContain('backgrounds/songs.jpg');
  });
  it('every part can be switched off by itself, and all of them together give the own look back', () => {
    const on = [...partsOf(full).keys()];
    expect(new Set(on)).toEqual(new Set(PARTS));
    expect(overlay(ui, full, PARTS)).toEqual({ ...ui, draw: PLAIN });
    expect(overlay(ui, full, ['colors']).theme.colors).toEqual(ui.theme.colors);
    expect(overlay(ui, full, ['colors']).lyrics.layout).toBe('scroll');
    expect(overlay(ui, full, ['list_background']).draw.stage).toHaveLength(2);
    expect(overlay(ui, full, ['lyric_font']).theme.font).toBe(ui.theme.font);
  });
  it('counts only the parts a skin has', () =>
    expect([...partsOf(make({ files: [file('judges/perfect.png')] as never }))]).toEqual([
      ['judges', 1],
    ]));
});
describe('pages without skin CSS', () => {
  it('covers settings, sign-in, setup and joining', () => {
    for (const p of ['/settings', '/settings/skins', '/login', '/setup', '/r/ABCD'])
      expect(bare(p), p).toBe(true);
    for (const p of ['/', '/songs', '/stage', '/result/1', '/remote', '/rooms', '/loginx'])
      expect(bare(p), p).toBe(false);
  });
});
describe('editor helpers', () => {
  it('sets and removes one field', () => {
    const a = withField({ lyrics: {}, pitch: {} } as never, 'pitch', 'glow', false);
    expect(a.pitch.glow).toBe(false);
    expect(withField(a, 'pitch', 'glow', undefined).pitch).toEqual({});
    expect(withField(a, 'theme', 'radius_px', 0).radius_px).toBe(0);
  });
  it('makes safe file names', () => {
    expect(plainName('My Petal (1).PNG', [])).toBe('my-petal-1');
    expect(plainName('桜.png', [])).toBe('file');
    expect(plainName('桜.png', ['file'])).toBe('file-2');
    expect(plainName('CON.png', [])).toBe('con-2');
  });
  it('finds a line', () => expect(lineRange('ab\ncde\nf', 2)).toEqual([3, 6]));
});
