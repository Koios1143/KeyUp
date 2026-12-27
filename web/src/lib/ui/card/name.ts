/** 文字寬度估計（單位 em）：中日韓全形 1，拉丁 0.56，窄字元 0.3。 */
export const ems = (s: string) => {
  let n = 0;
  for (const ch of s)
    n +=
      /[\u1100-\u11ff\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uff60\u{1f300}-\u{1faff}\u{20000}-\u{3ffff}]/u.test(
        ch,
      )
        ? 1
        : /[iljtfI.,'|! ]/.test(ch)
          ? 0.32
          : /[A-ZmwMW@%]/.test(ch)
            ? 0.72
            : 0.58;
  return n;
};
/** 名字放不下時先縮小，再換成兩行，最後才由樣式截斷。`room` 是基準字級下一行能放的 em 數。 */
export function fitName(
  name: string,
  room: number,
  max: 1 | 2 = 2,
): { scale: number; lines: 1 | 2 } {
  const n = ems(name) || 1;
  if (n <= room) return { scale: 1, lines: 1 };
  const one = room / n;
  if (one >= 0.72 || max === 1) return { scale: Math.max(0.62, one), lines: 1 };
  return { scale: Math.max(0.5, Math.min(0.72, (room * 1.8) / n)), lines: 2 };
}
