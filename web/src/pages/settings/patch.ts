/**
 * A local version of JSON merge patch (RFC 7396), used to update the screen first and to build
 * "Undo".
 */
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
/** The values before applying `p`, in the same shape as `p`; fields that did not exist are null. */
export function inverse<T>(target: T, p: Patch<T>): Patch<T> {
  const out: Obj = {};
  for (const [k, v] of Object.entries(p as Obj)) {
    if (v === undefined) continue;
    const old = (target as Obj | undefined)?.[k];
    out[k] = isObj(v) && isObj(old) ? inverse(old, v as Patch<Obj>) : (old ?? null);
  }
  return out as Patch<T>;
}
/** Paths of the leaf nodes in `p` that differ from the current values. */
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
