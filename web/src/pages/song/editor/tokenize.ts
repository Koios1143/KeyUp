/**
 * Split a lyric line into highlight units: one cell per CJK character, one per word for alphabetic
 * scripts. Punctuation and spaces attach to the neighboring character.
 */
const HAN = /[㐀-鿿豈-﫿々〇〆ヶ\u{20000}-\u{3ffff}]/u,
  KANA = /[ぁ-ゖァ-ヵヷ-ヺーゝゞヽヾ]/u,
  HANGUL = /[가-힣ᄀ-ᇿㄱ-ㆎ]/u,
  SMALL = /[ぁぃぅぇぉゃゅょゎァィゥェォャュョヮー]/u;
const OPEN = /[(（「『【[［《〈“‘«¿¡♪〝<＜{"]/u,
  LETTER = /[\p{L}\p{N}\p{M}]/u,
  JOIN = /['’\-‐‑·]/u;
export type CharKind = 'han' | 'kana' | 'hangul' | 'letter' | 'space' | 'open' | 'punct';
export const kindOf = (c: string): CharKind =>
  HAN.test(c)
    ? 'han'
    : KANA.test(c)
      ? 'kana'
      : HANGUL.test(c)
        ? 'hangul'
        : /\s/u.test(c)
          ? 'space'
          : LETTER.test(c)
            ? 'letter'
            : OPEN.test(c)
              ? 'open'
              : 'punct';

export function tokenize(text: string): string[] {
  const out: string[] = [];
  let lead = '',
    // lead: opening punctuation waiting for the next character; word: the previous cell can still
    // take letters
    word = false;
  const chars = [...text.replace(/\s+/gu, ' ').trim()];
  chars.forEach((c, i) => {
    const k = kindOf(c),
      last = out.length - 1;
    if (k === 'letter') {
      if (word && !lead) out[last] += c;
      else {
        out.push(lead + c);
        lead = '';
      }
      word = true;
    } else if (word && JOIN.test(c) && chars[i + 1] && kindOf(chars[i + 1]) === 'letter')
      out[last] += c;
    else if (
      k === 'kana' &&
      SMALL.test(c) &&
      !lead &&
      last >= 0 &&
      KANA.test([...out[last]].at(-1)!)
    )
      out[last] += c;
    else if (k === 'han' || k === 'kana' || k === 'hangul') {
      out.push(lead + c);
      lead = '';
      word = false;
    } else {
      word = false;
      if (k === 'open') lead += c;
      else if (lead) lead += c;
      else if (last >= 0) out[last] += c;
      else lead += c;
    }
  });
  if (lead) {
    if (out.length) out[out.length - 1] += lead;
    else out.push(lead);
  }
  return out;
}

/** The relative time it takes to sing this cell, used for even distribution. */
export function weight(text: string): number {
  let han = 0,
    letters = 0;
  for (const c of text) {
    const k = kindOf(c);
    if (k === 'letter') letters++;
    else if (k === 'han' || k === 'hangul' || (k === 'kana' && !SMALL.test(c))) han++;
  }
  return Math.max(0.5, han + (letters ? Math.max(0.8, letters / 4) : 0));
}

export type Piece = { text: string; same: boolean };
/** Longest common subsequence: returns the matched indexes. */
export function lcs<T>(
  a: readonly T[],
  b: readonly T[],
  eq: (x: T, y: T) => boolean = Object.is,
): [number, number][] {
  const n = a.length,
    m = b.length,
    w = m + 1,
    d = new Uint16Array((n + 1) * w);
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      d[i * w + j] = eq(a[i], b[j])
        ? d[(i + 1) * w + j + 1] + 1
        : Math.max(d[(i + 1) * w + j], d[i * w + j + 1]);
  const out: [number, number][] = [];
  let i = 0,
    j = 0;
  while (i < n && j < m) {
    if (eq(a[i], b[j])) out.push([i++, j++]);
    else if (d[(i + 1) * w + j] >= d[i * w + j + 1]) i++;
    else j++;
  }
  return out;
}
/** Mark where two texts differ. */
export function diffText(a: string, b: string): [Piece[], Piece[]] {
  const A = [...a],
    B = [...b],
    pairs = lcs(A, B),
    ka = new Set(pairs.map((p) => p[0])),
    kb = new Set(pairs.map((p) => p[1]));
  const group = (s: string[], keep: Set<number>) =>
    s.reduce<Piece[]>((o, c, i) => {
      const same = keep.has(i),
        l = o.at(-1);
      if (l && l.same === same) l.text += c;
      else o.push({ text: c, same });
      return o;
    }, []);
  return [group(A, ka), group(B, kb)];
}

/**
 * Split new text, keeping the original splits for the unchanged beginning and end (such as English
 * words already split into syllables).
 */
export function segment(old: readonly string[], text: string): string[] {
  const want = [...text.replace(/\s+/gu, ' ').trim()],
    have = [...old.join('').replace(/\s+/gu, ' ').trim()],
    parts = old.map((t) => [...t.replace(/\s+/gu, ' ')]);
  if (parts.length) {
    while (parts[0][0] === ' ') parts[0].shift();
    const l = parts.at(-1)!;
    while (l.at(-1) === ' ') l.pop();
  }
  if (parts.some((p) => !p.length) || parts.reduce((n, p) => n + p.length, 0) !== have.length)
    return tokenize(text);
  let pre = 0;
  while (pre < want.length && pre < have.length && want[pre] === have[pre]) pre++;
  if (pre === want.length && pre === have.length) return parts.map((p) => p.join(''));
  let suf = 0;
  while (
    suf < want.length - pre &&
    suf < have.length - pre &&
    want[want.length - 1 - suf] === have[have.length - 1 - suf]
  )
    suf++;
  // One more matching character is required beyond the boundary, so that a word being typed is not
  // cut apart.
  const head: string[] = [],
    tail: string[] = [];
  let a = 0,
    b = 0;
  for (const p of parts) {
    if (a + p.length >= pre) break;
    a += p.length;
    head.push(p.join(''));
  }
  for (const p of [...parts.slice(head.length)].reverse()) {
    if (b + p.length >= suf) break;
    b += p.length;
    tail.unshift(p.join(''));
  }
  const mid = want.slice(a, want.length - b).join(''),
    cut = tokenize(mid);
  if (!cut.length) return tokenize(text);
  if (/\s$/u.test(mid) && tail.length) cut[cut.length - 1] += ' ';
  return [...head, ...cut, ...tail];
}
