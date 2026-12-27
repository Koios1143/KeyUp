import { words, type Dict } from './state.svelte';
import zh from './zh-Hant';

type Leaves<T, P extends string = ''> = {
  [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`>;
}[keyof T & string];
export type Key = Leaves<typeof zh>;
/** 其他語言的字典要有一樣的鍵，缺少或多出來時型別檢查會失敗。 */
export type Same<T> = { [K in keyof T]: T[K] extends string ? string : Same<T[K]> };
export { LANGUAGES } from './state.svelte';
/** 目前的介面語言，日期與數字格式也用它。 */
export const lang = () => words.id;
const find = (d: Dict, k: string) =>
  k
    .split('.')
    .reduce<string | Dict | undefined>((o, p) => (typeof o === 'object' ? o[p] : undefined), d);
/** 取文案。`{name}` 換成參數；`{n|song|songs}` 依 `n` 是不是 1 選前者或後者。換語言時用到的畫面會跟著更新。 */
export function t(key: Key, params?: Record<string, string | number>): string {
  const s = find(words.dict, key) ?? find(zh, key);
  if (typeof s !== 'string') return key;
  return params
    ? s.replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (_, k, one, many) =>
        many === undefined ? String(params[k] ?? '') : String(params[k]) === '1' ? one : many,
      )
    : s;
}
