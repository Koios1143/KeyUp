import type { AppSettings, Scenario, Scenes, SceneSettings } from '@/lib/api';

/** Same as kara-core `scene.rs`, for mock data only. */
const START: SceneSettings = {
  start: 'songs',
  engine: 'auto',
  monitor: 'hardware',
  microphone: true,
  phone_remote: false,
  guests: false,
  approve_accounts: false,
  online_rooms: false,
  public_api: false,
  lan: false,
  https: 'off',
  fair_queue: false,
  max_per_person: null,
  autoplay: true,
  show_result_ms: 12000,
};
export function preset(id: Scenario, now: SceneSettings = START): SceneSettings {
  const speakers = id === 'console' || id === 'party',
    shared = id !== 'personal',
    open = speakers || id === 'server';
  return {
    ...now,
    start: 'songs',
    microphone: id !== 'server',
    phone_remote: shared,
    guests: shared,
    approve_accounts: shared,
    online_rooms: id === 'friends' || id === 'server',
    public_api: id === 'server',
    fair_queue: speakers,
    max_per_person: null,
    lan: open || (shared && now.lan),
    https: open && now.https === 'off' ? 'self_signed' : now.https,
    ...(id === 'party'
      ? { start: 'stage', max_per_person: 3, show_result_ms: 8000 }
      : id === 'friends'
        ? { start: 'room', engine: 'browser', monitor: 'software' }
        : id === 'server'
          ? { engine: 'browser' }
          : {}),
  };
}
export const sceneOf = (s: AppSettings): SceneSettings => ({
  start: s.start,
  engine: s.audio.engine,
  monitor: s.audio.monitor,
  microphone: s.features.microphone,
  phone_remote: s.features.phone_remote,
  guests: s.features.guests,
  approve_accounts: s.features.approve_accounts,
  online_rooms: s.features.online_rooms,
  public_api: s.features.public_api,
  lan: s.network.lan,
  https: s.network.https,
  fair_queue: s.party.fair_queue,
  max_per_person: s.party.max_per_person ?? null,
  autoplay: s.party.autoplay,
  show_result_ms: s.party.show_result_ms,
});
export function withScene(s: AppSettings, id: Scenario, x: SceneSettings): AppSettings {
  const scenes = { ...s.scenes, ...(id === s.scenario ? {} : { [s.scenario]: sceneOf(s) }) };
  delete scenes[id];
  const {
    start,
    engine,
    monitor,
    lan,
    https,
    fair_queue,
    max_per_person,
    autoplay,
    show_result_ms,
    ...features
  } = x;
  return {
    ...s,
    scenario: id,
    scenes,
    start,
    features: { ...s.features, ...features },
    audio: { ...s.audio, engine, monitor },
    network: { ...s.network, lan, https },
    party: { ...s.party, fair_queue, max_per_person, autoplay, show_result_ms },
  };
}
const to = (s: AppSettings, id: Scenario, fresh: boolean): SceneSettings => {
  const now = sceneOf(s);
  if (!fresh) {
    if (id === s.scenario) return now;
    const old = s.scenes?.[id];
    if (old) return old;
  }
  if (id !== s.scenario && (s.scenario === 'friends' || s.scenario === 'server')) {
    const o = s.scenes?.console ?? START;
    now.engine = o.engine;
    if (s.scenario === 'friends') now.monitor = o.monitor;
  }
  return preset(id, now);
};
/** The simulated host has speakers attached. */
const native = (id: Scenario, x: SceneSettings) =>
  x.engine === 'native' || (x.engine === 'auto' && (id === 'console' || id === 'party'));
export const mockScenes = (s: AppSettings): Scenes => ({
  current: s.scenario,
  scenes: (['personal', 'console', 'party', 'friends', 'server'] as Scenario[]).map((id) => {
    const settings = to(s, id, false),
      p = to(s, id, true);
    return {
      id,
      used: id === s.scenario || !!s.scenes?.[id],
      native: native(id, settings),
      settings,
      preset: p,
      preset_native: native(id, p),
    };
  }),
});
export const mockSwitch = (
  s: AppSettings,
  b: { scenario: Scenario; adjust?: Partial<SceneSettings>; reset?: boolean },
) => withScene(s, b.scenario, { ...to(s, b.scenario, !!b.reset), ...b.adjust });
