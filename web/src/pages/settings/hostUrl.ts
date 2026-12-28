/**
 * Private network ranges, Tailscale and local names. These addresses do not cross the public
 * network, so http is acceptable.
 */
export function isPrivate(h: string): boolean {
  if (
    h === 'localhost' ||
    /\.(ts\.net|local|lan|home\.arpa)$/.test(h) ||
    /^\[(::1|f[cd][0-9a-f]{2}:.*|fe80:.*)\]$/i.test(h)
  )
    return true;
  const p = h.split('.').map(Number);
  if (p.length !== 4 || p.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return false;
  return (
    p[0] === 10 ||
    p[0] === 127 ||
    (p[0] === 192 && p[1] === 168) ||
    (p[0] === 172 && p[1] >= 16 && p[1] <= 31) ||
    (p[0] === 100 && p[1] >= 64 && p[1] <= 127)
  );
}
/**
 * Normalize the host URL typed by the user. Without http: private addresses use http, others use
 * https. Public URLs must use https.
 */
export function hostUrl(text: string): { url: string } | { error: 'bad' | 'insecure' } {
  const v = text.trim(),
    full = /^[a-z]+:\/\//i.test(v) ? v : `http://${v}`;
  if (!v || /\s/.test(v) || /^\d+$/.test(v) || !URL.canParse(full)) return { error: 'bad' };
  const u = new URL(full);
  if (!/^https?:$/.test(u.protocol) || !u.hostname || u.username || u.password)
    return { error: 'bad' };
  if (full !== v && !isPrivate(u.hostname)) {
    if (!u.hostname.includes('.')) return { error: 'bad' };
    return { url: `https://${u.host}` };
  }
  return u.protocol === 'http:' && !isPrivate(u.hostname)
    ? { error: 'insecure' }
    : { url: u.origin };
}
