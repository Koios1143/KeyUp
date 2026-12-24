/** 只接受站內路徑，避免被帶到其他網站。 */
export const safeNext = (s: string | null) => (s && /^\/(?![/\\])/.test(s) && !s.startsWith('/login') ? s : null);
