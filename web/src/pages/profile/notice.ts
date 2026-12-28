import type { Badge, Profile } from '@/lib/api/types';

/**
 * One performance often earns several badges at once, and the server sends one message for each.
 * Collect messages over a short time and merge them into one notification.
 */
export function collect(show: (names: string[]) => void, wait = 400) {
  let got = new Map<string, string>(),
    timer: ReturnType<typeof setTimeout> | undefined;
  return {
    /**
     * Notify only the user who earned it. The stage has its own result screen, so skip when
     * `quiet`.
     */
    add(
      m: { profile: Profile; badge: Badge },
      me: string | null | undefined,
      quiet: boolean,
      name: (b: Badge) => string,
    ) {
      if (quiet || !me || m.profile.id !== me || got.has(m.badge.id)) return;
      got.set(m.badge.id, name(m.badge));
      clearTimeout(timer);
      timer = setTimeout(() => {
        const list = [...got.values()];
        got = new Map();
        show(list);
      }, wait);
    },
    stop() {
      clearTimeout(timer);
      got.clear();
    },
  };
}
