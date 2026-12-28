/** Haptic feedback. iOS Safari does not support it and is silently skipped. */
export const tick = (ms: number | number[] = 10) => {
  try {
    navigator.vibrate?.(ms);
  } catch {
    /* Ignore */
  }
};
