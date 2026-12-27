import { t } from '../i18n';
import { ApiFail } from './client';
import type { ApiError } from './types';
/** 錯誤代碼的說明文字；知道上限是多少時一併寫出。 */
export const codeText = (e: Pick<ApiError, 'code' | 'limit'> | null | undefined) =>
  e?.code === 'song_too_long' && e.limit
    ? t('import.too_long', { n: e.limit.max })
    : t(`error.${e?.code ?? 'internal'}`);
/** 失敗原因的說明文字。 */
export const errorText = (e: unknown) => codeText(e instanceof ApiFail ? e : null);
