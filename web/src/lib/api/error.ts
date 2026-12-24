import { t } from '../i18n';
import { ApiFail } from './client';
/** 失敗原因的說明文字。 */
export const errorText = (e: unknown) => t(`error.${e instanceof ApiFail ? e.code : 'internal'}`);
