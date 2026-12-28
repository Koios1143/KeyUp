import { t } from '../i18n';
import { ApiFail } from './client';
import type { ApiError } from './types';
/** Description of an error code; includes the limit when it is known. */
export const codeText = (e: Pick<ApiError, 'code' | 'limit'> | null | undefined) =>
  e?.code === 'song_too_long' && e.limit
    ? t('import.too_long', { n: e.limit.max })
    : t(`error.${e?.code ?? 'internal'}`);
/** Description of the reason for a failure. */
export const errorText = (e: unknown) => codeText(e instanceof ApiFail ? e : null);
