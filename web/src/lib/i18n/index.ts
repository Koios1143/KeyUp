import { words, type Dict } from './state.svelte';
import zh from './zh-Hant';

type Leaves<T, P extends string = ''> = {
  [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`>;
}[keyof T & string];
export type Key = Leaves<typeof zh>;
/**
 * Dictionaries of other languages must have the same keys; missing or extra ones fail type
 * checking.
 */
export type Same<T> = { [K in keyof T]: T[K] extends string ? string : Same<T[K]> };
export { LANGUAGES } from './state.svelte';
/** The current interface language, also used for date and number formats. */
export const lang = () => words.id;
const find = (d: Dict, k: string) =>
  k
    .split('.')
    .reduce<string | Dict | undefined>((o, p) => (typeof o === 'object' ? o[p] : undefined), d);
/**
 * Get interface text. `{name}` is replaced by a parameter; `{n|song|songs}` picks the former or
 * latter depending on whether `n` is 1. The views using it update when the language changes.
 */
export function t(key: Key, params?: Record<string, string | number>): string {
  const s = find(words.dict, key) ?? find(zh, key);
  if (typeof s !== 'string') return key;
  return params
    ? s.replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (_, k, one, many) =>
        many === undefined ? String(params[k] ?? '') : String(params[k]) === '1' ? one : many,
      )
    : s;
}
