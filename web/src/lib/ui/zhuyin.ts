/**
 * Convert Hanyu Pinyin to Zhuyin, with the same rules as `readings/zh.rs` in kara-lyrics. The chart
 * stores Pinyin and is converted only for display.
 */
const INITIALS = [
  ['zh', 'ㄓ'],
  ['ch', 'ㄔ'],
  ['sh', 'ㄕ'],
  ['b', 'ㄅ'],
  ['p', 'ㄆ'],
  ['m', 'ㄇ'],
  ['f', 'ㄈ'],
  ['d', 'ㄉ'],
  ['t', 'ㄊ'],
  ['n', 'ㄋ'],
  ['l', 'ㄌ'],
  ['g', 'ㄍ'],
  ['k', 'ㄎ'],
  ['h', 'ㄏ'],
  ['j', 'ㄐ'],
  ['q', 'ㄑ'],
  ['x', 'ㄒ'],
  ['r', 'ㄖ'],
  ['z', 'ㄗ'],
  ['c', 'ㄘ'],
  ['s', 'ㄙ'],
] as const;
const FINALS: Record<string, string> = {
  a: 'ㄚ',
  o: 'ㄛ',
  e: 'ㄜ',
  ai: 'ㄞ',
  ei: 'ㄟ',
  ao: 'ㄠ',
  ou: 'ㄡ',
  an: 'ㄢ',
  en: 'ㄣ',
  ang: 'ㄤ',
  eng: 'ㄥ',
  er: 'ㄦ',
  r: 'ㄦ',
  i: 'ㄧ',
  ia: 'ㄧㄚ',
  io: 'ㄧㄛ',
  ie: 'ㄧㄝ',
  iao: 'ㄧㄠ',
  iu: 'ㄧㄡ',
  ian: 'ㄧㄢ',
  in: 'ㄧㄣ',
  iang: 'ㄧㄤ',
  ing: 'ㄧㄥ',
  iai: 'ㄧㄞ',
  u: 'ㄨ',
  ua: 'ㄨㄚ',
  uo: 'ㄨㄛ',
  uai: 'ㄨㄞ',
  ui: 'ㄨㄟ',
  uei: 'ㄨㄟ',
  uan: 'ㄨㄢ',
  un: 'ㄨㄣ',
  uen: 'ㄨㄣ',
  uang: 'ㄨㄤ',
  ong: 'ㄨㄥ',
  ueng: 'ㄨㄥ',
  v: 'ㄩ',
  ve: 'ㄩㄝ',
  van: 'ㄩㄢ',
  vn: 'ㄩㄣ',
  iong: 'ㄩㄥ',
};
const MARK: Record<string, string> = { '\u0301': 'ˊ', '\u030c': 'ˇ', '\u0300': 'ˋ', '\u0304': '' };
const Y: Record<string, string> = {
  u: 'v',
  ue: 've',
  uan: 'van',
  un: 'vn',
  i: 'i',
  in: 'in',
  ing: 'ing',
  ong: 'iong',
  ou: 'iu',
};

/** One syllable. Returns null if it is not Pinyin. */
export function zhuyin(pinyin: string): string | null {
  const d = pinyin.trim().toLowerCase().normalize('NFD'),
    tone = /[\u0300\u0301\u0304\u030c]/.exec(d)?.[0],
    s = d.replace(/u\u0308/g, 'v').replace(/[\u0300-\u036f]/g, '');
  if (!/^[a-z]+$/.test(s)) return null;
  let ini = '',
    key: string,
    fin = s;
  if (s[0] === 'y') fin = Y[s.slice(1)] ?? `i${s.slice(1)}`;
  else if (s[0] === 'w') fin = s === 'wu' ? 'u' : `u${s.slice(1)}`;
  else {
    const i = INITIALS.find(([p]) => s.startsWith(p) && s.length > p.length);
    if (i) {
      [key, ini] = i;
      fin = s.slice(key.length);
      if (/[jqx]/.test(key) && fin[0] === 'u') fin = `v${fin.slice(1)}`;
      if (fin === 'i' && /^(zh|ch|sh|r|z|c|s)$/.test(key)) fin = '';
    }
  }
  const f = fin ? FINALS[fin] : '';
  if (f === undefined) return null;
  return tone === undefined ? `˙${ini}${f}` : ini + f + MARK[tone];
}
/**
 * Reading of a word: several syllables separated by spaces are converted one by one, and left as is
 * if any is unrecognized.
 */
export function asZhuyin(ruby: string): string {
  const all = ruby.split(/\s+/).filter(Boolean).map(zhuyin);
  return all.length && all.every((x) => x !== null) ? all.join(' ') : ruby;
}
