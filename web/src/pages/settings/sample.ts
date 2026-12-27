/** An original short phrase and melody for the preview, not taken from any song. */
export type Tok = {
  text: string;
  ruby?: string;
  roman: string;
  start: number;
  end: number;
  midi: number;
};
export type Sample = { tokens: Tok[]; translation: string };
const k = (
  text: string,
  ruby: string | undefined,
  roman: string,
  start: number,
  end: number,
  midi: number,
): Tok => ({ text, ruby, roman, start, end, midi });
export const LOOP = 11;
export const LINES: Sample[] = [
  {
    translation: '在夜晚的車站等電車',
    tokens: [
      k('夜', 'よる', 'yoru', 0.6, 1.2, 60),
      k('の', undefined, 'no', 1.2, 1.5, 62),
      k('駅', 'えき', 'eki', 1.5, 2.1, 64),
      k('で', undefined, 'de', 2.1, 2.5, 62),
      k('電車', 'でんしゃ', 'densha', 2.7, 3.4, 65),
      k('を', undefined, 'o', 3.4, 3.7, 64),
      k('待', 'ま', 'ma', 3.7, 4, 62),
      k('つ', undefined, 'tsu', 4, 4.9, 67),
    ],
  },
  {
    translation: '雨滴落在窗上',
    tokens: [
      k('窓', 'まど', 'mado', 5.5, 6.1, 65),
      k('に', undefined, 'ni', 6.1, 6.4, 64),
      k('雨', 'あめ', 'ame', 6.4, 7, 62),
      k('が', undefined, 'ga', 7, 7.3, 60),
      k('落', 'お', 'o', 7.3, 7.7, 62),
      k('ちる', undefined, 'chiru', 7.7, 8.8, 59),
    ],
  },
  {
    translation: '等待早晨的光',
    tokens: [
      k('朝', 'あさ', 'asa', 11.6, 12.2, 60),
      k('の', undefined, 'no', 12.2, 12.5, 62),
      k('光', 'ひかり', 'hikari', 12.5, 13.2, 64),
      k('を', undefined, 'o', 13.2, 13.5, 62),
      k('待', 'ま', 'ma', 13.7, 14, 65),
      k('つ', undefined, 'tsu', 14, 15, 64),
    ],
  },
];
export const NOTES = LINES.slice(0, 2).flatMap((l) => l.tokens);
/** Demo singing: close to the correct pitch, with a little glide and vibrato. */
export function voice(sec: number): number | null {
  const s = ((sec % LOOP) + LOOP) % LOOP,
    n = NOTES.find((x) => s >= x.start && s < x.end);
  if (!n) return null;
  const d = s - n.start;
  return (
    n.midi -
    0.9 * Math.exp(-d * 16) +
    (d > 0.45 ? 0.32 * Math.sin((d - 0.45) * 36) : 0.12 * Math.sin(s * 9))
  );
}
