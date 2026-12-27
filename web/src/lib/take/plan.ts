/** 接力：把「哪一句由誰唱」寫進譜面，之後的歌詞、音高與評分都當成有分部的歌處理。 */
import type { Chart, Part } from '@/lib/api/types';

/** 接力最多 8 個人，依加入的順序。 */
export const EACH: readonly Part[] = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
const partOf = (c: string): Part | null =>
  c === '*' ? 'all' : (EACH as readonly string[]).includes(c) ? (c as Part) : null;

/** `plan` 一句一個字，順序和 `Chart.lines` 相同；`*` 是一起唱。沒有分配、長度不同或有不認得的字時，回傳原本的譜面。和 crates/kara-core/src/relay.rs 的 `relay_chart` 相同。 */
export function applyPlan(c: Chart, plan: string | null | undefined): Chart {
  const who = [...(plan ?? '')].map(partOf);
  if (!who.length || who.length !== c.lines.length || who.includes(null)) return c;
  // 沒有對應到字的音符算在時間上最近的那一句
  const near = (ms: number) => c.lines.findIndex((l) => !l.background && ms < l.end_ms);
  return {
    ...c,
    lines: c.lines.map((l, i) => ({ ...l, part: who[i]! })),
    notes: c.notes.map((n) => {
      const p = who[n.line ?? near(n.start_ms)];
      return p ? { ...n, part: p } : n;
    }),
  };
}
