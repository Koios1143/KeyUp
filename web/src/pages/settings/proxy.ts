const SCHEME = /^([a-z][a-z0-9+.-]*):\/\//i,
  KNOWN = ['http', 'https', 'socks4', 'socks4a', 'socks5', 'socks5h'];
export const scheme = (v: string) => SCHEME.exec(v)?.[1].toLowerCase() ?? null;
/** 要有協定與主機，例如 http://127.0.0.1:8080。 */
export const proxyOk = (v: string) => !v || (KNOWN.includes(scheme(v) ?? '') && URL.canParse(v));
/** 伺服器只能透過 http 代理讀取 YouTube 與 Bilibili 以外的網站和封面。 */
export const limited = (v: string) => {
  const s = scheme(v);
  return !!s && s !== 'http';
};
