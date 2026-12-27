/** 觸覺回饋。iOS Safari 不支援，會直接略過。 */
export const tick = (ms: number | number[] = 10) => {
  try {
    navigator.vibrate?.(ms);
  } catch {
    /* 略 */
  }
};
