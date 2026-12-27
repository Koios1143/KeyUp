import type { Badge, Profile } from '@/lib/api/types';

/** 同一次演唱常會同時取得好幾個徽章，伺服器每個送一則。收集短時間內的訊息，合成一則通知。 */
export function collect(show: (names: string[]) => void, wait = 400) {
  let got = new Map<string, string>(),
    timer: ReturnType<typeof setTimeout> | undefined;
  return {
    /** 只通知本人。舞台有自己的結果畫面，`quiet` 時略過。 */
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
