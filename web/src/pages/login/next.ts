/** Accept only in-site paths, to avoid being redirected to another website. */
export const safeNext = (s: string | null) =>
  s && /^\/(?![/\\])/.test(s) && !s.startsWith('/login') ? s : null;
