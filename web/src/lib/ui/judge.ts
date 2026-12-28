import type { Judge } from '@/lib/api/types';

/** Judgement colors, shared by the stage, results and settings preview. */
export const JUDGE: Record<Judge, string> = {
  perfect: '#ffd75e',
  great: '#7fd0ff',
  good: '#8fe3b0',
  miss: '#ff9a8a',
};
