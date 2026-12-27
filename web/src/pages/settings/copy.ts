import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
/** 區網的 http 網址沒有 Clipboard API，改用舊方法。 */
export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const x = document.createElement('textarea');
    x.value = text;
    x.style.cssText = 'position:fixed;opacity:0';
    (document.querySelector('dialog[open]') ?? document.body).append(x);
    x.select();
    const ok = document.execCommand('copy');
    x.remove();
    if (!ok) return;
  }
  toast(t('settings.copied'));
}
