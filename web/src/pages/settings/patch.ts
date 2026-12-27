/** JSON merge patch（RFC 7396）的本機版本，用來先更新畫面與產生「復原」。 */
export type Patch<T> = {
  [K in keyof T]?: T[K] extends readonly unknown[]
    ? T[K]
    : NonNullable<T[K]> extends object
      ? Patch<NonNullable<T[K]>> | Extract<T[K], null>
      : T[K] | null;
};
type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v);

export function apply<T>(target: T, p: Patch<T>): T {
  const out: Obj = { ...(target as Obj) };
  for (const [k, v] of Object.entries(p as Obj)) {
    if (v === undefined) continue;
    if (v === null) delete out[k];
    else out[k] = isObj(v) ? apply(isObj(out[k]) ? (out[k] as Obj) : {}, v as Patch<Obj>) : v;
  }
  return out as T;
}
/** 套用 `p` 之前的值，形狀與 `p` 相同；原本沒有的欄位為 null。 */
export function inverse<T>(target: T, p: Patch<T>): Patch<T> {
  const out: Obj = {};
  for (const [k, v] of Object.entries(p as Obj)) {
    if (v === undefined) continue;
    const old = (target as Obj | undefined)?.[k];
    out[k] = isObj(v) && isObj(old) ? inverse(old, v as Patch<Obj>) : (old ?? null);
  }
  return out as Patch<T>;
}
/** `p` 之中與目前值不同的葉節點路徑。 */
export function changes<T>(target: T, p: Patch<T>, at = ''): string[] {
  return Object.entries(p as Obj).flatMap(([k, v]) => {
    const old = (target as Obj | undefined)?.[k];
    return isObj(v)
      ? changes(old as Obj, v as Patch<Obj>, `${at}${k}.`)
      : (old ?? null) === v
        ? []
        : [`${at}${k}`];
  });
}
