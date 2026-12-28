export type ToastKind = 'info' | 'bad';
type Item = {
  id: number;
  text: string;
  kind: ToastKind;
  action?: { label: string; run: () => void };
};
let n = 0;
export const toasts = $state<{ items: Item[] }>({ items: [] });
export function toast(text: string, kind: ToastKind = 'info', action?: Item['action']) {
  const id = ++n;
  toasts.items = [...toasts.items.slice(-2), { id, text, kind, action }];
  setTimeout(
    () => {
      toasts.items = toasts.items.filter((x) => x.id !== id);
    },
    action || kind === 'bad' ? 5000 : 2400,
  );
}
