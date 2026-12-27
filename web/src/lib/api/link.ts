import { del, get, post } from './client';
import type { AddressCheck, LinkStatus } from './types';

/** 給外面的朋友用的邀請連結。只有擁有者能用。 */
export const link = {
  status: () => get<LinkStatus>('/link'),
  /** `download`：看過要下載什麼，也同意了。 */
  start: (download = false) => post<LinkStatus>('/link', { download }),
  stop: () => del('/link'),
  /** 從主機連自己的網址。 */
  check: () => post<AddressCheck>('/link/check'),
};
