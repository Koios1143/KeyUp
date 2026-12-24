import zh from './zh-Hant';

type Leaves<T, P extends string = ''> = { [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`> }[keyof T & string];
export type Key = Leaves<typeof zh>;
type Dict = { [k: string]: string | Dict };
let dict: Dict = zh;
export const setDict = (d: Dict) => { dict = d; };
const find = (d: Dict, k: string) => k.split('.').reduce<string | Dict | undefined>((o, p) => (typeof o === 'object' ? o[p] : undefined), d);
/** 取文案。`{name}` 會被參數取代。 */
export function t(key: Key, params?: Record<string, string | number>): string {
  const s = find(dict, key) ?? find(zh, key);
  if (typeof s !== 'string') return key;
  return params ? s.replace(/\{(\w+)\}/g, (_, k) => String(params[k] ?? '')) : s;
}
