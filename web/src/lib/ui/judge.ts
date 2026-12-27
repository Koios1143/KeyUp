import type { Judge } from '@/lib/api/types';

/** 判定的顏色，舞台、成績與設定預覽共用。 */
export const JUDGE: Record<Judge, string> = {
  perfect: '#ffd75e',
  great: '#7fd0ff',
  good: '#8fe3b0',
  miss: '#ff9a8a',
};
