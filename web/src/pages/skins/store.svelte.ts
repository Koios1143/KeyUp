import { api, ApiFail, type Skin } from '@/lib/api';
import type { SkinTheme } from '@/lib/api/types';
import { t } from '@/lib/i18n';
import { skin } from '@/lib/state/skin.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { sendFile } from '../import/files';
import { cssText } from './css';

export const MAX_BYTES = 100 * 1024 * 1024,
  ACCEPT = '.kuskin,application/zip';
/** Explanation of an error. On import it also names the file and the line of CSS. */
export function why(e: unknown): string {
  if (!(e instanceof ApiFail)) return t('error.internal');
  const css = e.css[0];
  return [
    t(`error.${e.code}`),
    css ? cssText(css) : e.file ? t('skin.in_file', { file: e.file }) : '',
  ]
    .filter(Boolean)
    .join(' ');
}
/** Files being imported. Kept in a module so that it continues after leaving this page. */
class Imports {
  now = $state<{ name: string; p: number } | null>(null);
  error = $state<string | null>(null);
  /** Returns the imported skin; on failure the explanation stays on screen. */
  async add(files: File[]): Promise<Skin | null> {
    if (this.now) return null;
    this.error = null;
    let last: Skin | null = null;
    for (const f of files) {
      if (!/\.(kuskin|zip)$/i.test(f.name)) {
        this.error = t('skin.bad_type', { name: f.name });
        continue;
      }
      if (f.size > MAX_BYTES) {
        this.error = t('skin.bad_size', { name: f.name });
        continue;
      }
      this.now = { name: f.name, p: 0 };
      try {
        last = await sendFile<Skin>(
          '/skins',
          f,
          (p) => {
            if (this.now) this.now = { ...this.now, p };
          },
          new AbortController().signal,
        );
        skin.swap(last);
        toast(t('skin.imported', { name: last.name }));
      } catch (e) {
        this.error = t('skin.failed', { name: f.name, why: why(e) });
      }
    }
    this.now = null;
    return last;
  }
}
export const imports = new Imports();

export const EMPTY: SkinTheme = { lyrics: {}, pitch: {} };
/** Write the currently visible look into a new skin. */
export function themeNow(): SkinTheme {
  const { theme: th, lyrics: l, pitch: p } = $state.snapshot(skin.look) as typeof skin.look;
  return {
    colors: [...th.colors],
    radius_px: th.radius_px,
    glass_opacity: th.glass_opacity,
    glass_blur_px: th.glass_blur_px,
    font: th.font.startsWith('skin:') ? null : th.font,
    song_row: th.song_row,
    lyrics: { layout: l.layout, scale: l.scale, outline: l.outline, idle_opacity: l.idle_opacity },
    pitch: { style: p.style },
  };
}
export async function create(author: string): Promise<Skin | null> {
  try {
    const names = new Set(skin.list.items.map((s) => s.name)),
      base = t('skin.new_name');
    let name = base;
    for (let i = 2; names.has(name); i++) name = `${base} ${i}`;
    const s = await api.newSkin({ name, author, theme: themeNow() });
    skin.swap(s);
    return s;
  } catch (e) {
    toast(why(e), 'bad');
    return null;
  }
}
