import { expect, it } from 'vitest';
import { keepsShell } from './shell';

it('keeps the offline page only where the certificate can be trusted', () => {
  for (const h of ['localhost', '127.0.0.1', 'sing.example.com', 'box.tail1.ts.net'])
    expect(keepsShell(h), h).toBe(true);
  for (const h of ['192.168.1.188', '10.42.0.1', '[fd00::1]', 'karaoke.local', 'mytikas'])
    expect(keepsShell(h), h).toBe(false);
});
