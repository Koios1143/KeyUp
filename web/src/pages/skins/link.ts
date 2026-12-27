/**
 * Messages between the management page and the preview frame. Both are our own pages, so only the
 * same origin is accepted.
 */
import type { Skin, SkinPart, UiPrefs } from '@/lib/api/types';
export type ToPreview = { ku: 'skin-show'; skin: Skin | null; off: SkinPart[]; ui: UiPrefs };
export type FromPreview = { ku: 'skin-ready' } | { ku: 'skin-size'; height: number };
export const send = (to: Window | null | undefined, m: ToPreview | FromPreview) =>
  to?.postMessage(m, location.origin);
export const read = <T extends { ku: string }>(
  e: MessageEvent,
  from: Window | null | undefined,
): T | null =>
  e.origin === location.origin && e.source === from && typeof (e.data as T | null)?.ku === 'string'
    ? (e.data as T)
    : null;
