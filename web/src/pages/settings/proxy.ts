const SCHEME = /^([a-z][a-z0-9+.-]*):\/\//i,
  KNOWN = ['http', 'https', 'socks4', 'socks4a', 'socks5', 'socks5h'];
export const scheme = (v: string) => SCHEME.exec(v)?.[1].toLowerCase() ?? null;
/** Requires a scheme and host, such as http://127.0.0.1:8080. */
export const proxyOk = (v: string) => !v || (KNOWN.includes(scheme(v) ?? '') && URL.canParse(v));
/**
 * The server can only read sites other than YouTube and Bilibili, and covers, through an http
 * proxy.
 */
export const limited = (v: string) => {
  const s = scheme(v);
  return !!s && s !== 'http';
};
