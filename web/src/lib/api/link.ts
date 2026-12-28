import { del, get, post } from './client';
import type { AddressCheck, LinkStatus } from './types';

/** Invite link for friends outside the network. Owner only. */
export const link = {
  status: () => get<LinkStatus>('/link'),
  /** `download`: what will be downloaded has been shown and accepted. */
  start: (download = false) => post<LinkStatus>('/link', { download }),
  stop: () => del('/link'),
  /** Connect to your own URL from the host. */
  check: () => post<AddressCheck>('/link/check'),
};
