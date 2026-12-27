import type { CssProblem, Skin, SkinTheme } from '@/lib/api/types';
import { t } from '@/lib/i18n';
import { stem } from '@/lib/skin/overlay';

/** One CSS problem: the line number and why it is not allowed. */
export const cssText = (p: CssProblem) =>
  `${t('skin.ed.css_line', { n: p.line })}${t('common.sep.colon')}${t(`skin.ed.rule.${p.rule}`, { x: p.text })}`;
/** The range of line n within the text, selected when the problem is clicked. */
export function lineRange(text: string, line: number): [number, number] {
  const l = text.split('\n'),
    a = l.slice(0, line - 1).reduce((n, x) => n + x.length + 1, 0);
  return [a, a + (l[line - 1]?.length ?? 0)];
}
export const fileAt = (s: Skin, place: string) => s.files.find((f) => stem(f.path) === place);
/** Change one field; undefined removes it, so everyone uses their own setting. */
export function withField(
  th: SkinTheme,
  group: 'theme' | 'lyrics' | 'pitch',
  key: string,
  v: unknown,
): SkinTheme {
  const set = <T extends object>(o: T) => {
    const r = { ...o, [key]: v } as Record<string, unknown>;
    if (v === undefined || v === null) delete r[key];
    return r as T;
  };
  return group === 'theme' ? set(th) : { ...th, [group]: set(th[group]) };
}
/**
 * File name for use in CSS: keep the original Latin letters and replace other characters with
 * hyphens.
 */
export function plainName(name: string, taken: string[]): string {
  const base =
    name
      .replace(/\.[^.]*$/, '')
      .normalize('NFKD')
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 40) || 'file';
  let n = base;
  for (let i = 2; taken.includes(n) || /^(con|prn|aux|nul|com\d|lpt\d)$/.test(n); i++)
    n = `${base}-${i}`;
  return n;
}
export const TEMPLATE = `/* KeyUp skin. Full guide: docs/SKINS.md
   Select elements with [data-skin="..."]. Files: url(images/name.png)
   Settings, sign-in and dialogs are never styled. */

:root {
  /* --ink: #fff; text */
  /* --fill-2: rgb(255 255 255 / .15); buttons */
}

[data-skin="nav"] { }
[data-skin="song-row"] { }
[data-skin="song-title"] { }
[data-skin="stage-song"] { }
[data-skin="result"] [data-skin="score"] { }
`;
