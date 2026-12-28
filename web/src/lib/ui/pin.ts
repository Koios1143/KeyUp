/**
 * Minimum digits for a new PIN. When other devices can connect, the server requires at least 6 for
 * the owner; the interface applies the same rule to everyone, so nothing has to change later when
 * access is opened or someone becomes the owner. Older 4-digit PINs can still sign in.
 */
export const PIN_MIN = 6;
/** A PIN is always digits, so a phone's numeric keypad can type it. */
export const pinOk = (pin: string) =>
  /^\d+$/.test(pin) && pin.length >= PIN_MIN && pin.length <= 32;
