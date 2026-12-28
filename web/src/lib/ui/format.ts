import { lang, t } from '../i18n';
export const clock = (ms: number) => {
  const s = Math.max(0, Math.round(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};
export const keyText = (k: number) =>
  k === 0 ? t('common.key_original') : `${k > 0 ? '+' : '−'}${Math.abs(k)}`;
const NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
export const noteName = (m: number) =>
  `${NAMES[((Math.round(m) % 12) + 12) % 12]}${Math.floor(Math.round(m) / 12) - 1}`;
export const ago = (ms: number) => {
  const d = (Date.now() - ms) / 864e5,
    f = new Intl.RelativeTimeFormat(lang(), { numeric: 'auto' });
  return d < 1 / 24
    ? f.format(-Math.round(d * 1440), 'minute')
    : d < 1
      ? f.format(-Math.round(d * 24), 'hour')
      : d < 30
        ? f.format(-Math.round(d), 'day')
        : new Date(ms).toLocaleDateString(lang());
};
export const bytes = (n: number) =>
  n > 1e9
    ? `${(n / 1e9).toFixed(1)} GB`
    : n && n < 1e6
      ? `${Math.ceil(n / 1e3)} KB`
      : `${Math.round(n / 1e6)} MB`;
