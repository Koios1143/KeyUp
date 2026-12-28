/**
 * Whether this address may use the offline shell. IP addresses and .local names can only have a
 * self-signed certificate: once the browser forgets that the user skipped the warning, the shell
 * would still appear instead of the warning, and the user only sees "cannot connect" with no way on.
 */
export const keepsShell = (host: string) =>
  host === 'localhost' ||
  host === '127.0.0.1' ||
  !(
    /^[\d.]+$/.test(host) ||
    host.startsWith('[') ||
    host.endsWith('.local') ||
    !host.includes('.')
  );
