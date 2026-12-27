import type {
  AppSettings,
  DownloadPlan,
  HardwareInfo,
  ModelInfo,
  ModelOptions,
  ModelPreset,
  ModelTier,
  PlanItem,
  PlanRequest,
} from '@/lib/api';

type Real = 'max' | 'standard';
const Q17 = 'qwen3-asr-1.7b',
  Q06 = 'qwen3-asr-0.6b';
/** Default models for the demo; the real list is decided by the server. */
const PICK: Record<Real, Record<string, string[]>> = {
  max: {
    separation: ['bs-roformer-leap-xe'],
    'separation.karaoke': ['bs-roformer-karaoke-anvuew'],
    'asr.zh': [Q17],
    'asr.ja': [Q17],
    'asr.ko': [Q17],
    'asr.yue': [Q17],
    'asr.nan': ['firered-asr2-aed'],
    'asr.en': ['cohere-transcribe-2'],
    lid: [Q17],
    'align.zh': ['mms-fa', 'w2v-bert-lyrics'],
    'align.ko': ['mms-fa', 'w2v-bert-lyrics'],
    'align.nan': ['mms-fa', 'w2v-bert-lyrics'],
    'align.yue': ['mms-fa', 'w2v-bert-lyrics'],
    'align.ja': ['mms-fa', 'w2v-bert-lyrics', 'wav2vec2-ja'],
    'align.en': ['w2v-bert-lyrics', 'hubert-en', 'mms-fa'],
    vad: ['firered-vad'],
    f0: ['rmvpe'],
    notes: ['game-1.0.3-large'],
    beats: ['beat-this'],
  },
  standard: {
    separation: ['mel-roformer-kim'],
    'separation.karaoke': ['bs-roformer-karaoke-anvuew'],
    'asr.zh': [Q06],
    'asr.ja': [Q06],
    'asr.ko': [Q06],
    'asr.yue': [Q06],
    'asr.nan': [Q06],
    'asr.en': ['cohere-transcribe-2-nano'],
    lid: [Q06],
    'align.zh': ['mms-fa'],
    'align.ko': ['mms-fa'],
    'align.nan': ['mms-fa'],
    'align.yue': ['mms-fa'],
    'align.ja': ['mms-fa'],
    'align.en': ['w2v-bert-lyrics'],
    vad: ['firered-vad'],
    f0: ['rmvpe'],
    notes: ['game-1.0.3-medium'],
    beats: ['beat-this'],
  },
};
export function mockPlan(
  models: ModelInfo[],
  extra: PlanItem[],
  saved: AppSettings['models'],
  best: ModelTier,
  r: PlanRequest,
): DownloadPlan {
  const wish = r.tier ?? saved.tier,
    tier = wish === 'auto' ? best : wish,
    languages = r.languages ?? saved.languages,
    over = r.overrides ?? saved.overrides,
    items: PlanItem[] = [],
    defaults: Record<string, string> = {};
  if (tier === 'max' || tier === 'standard')
    for (const [task, usual] of Object.entries(PICK[tier])) {
      const lang = languages.find((l) => task.endsWith(`.${l}`)),
        each = /^(asr|align)\./.test(task),
        ids = task === 'lid' && languages.includes('yue') ? ['firered-lid'] : usual;
      if (
        (each && !lang) ||
        (task === 'separation.karaoke' && !(r.split_backing ?? saved.split_backing))
      )
        continue;
      defaults[task] = ids[0];
      for (const id of [over[task] ?? ids[0], ...ids.slice(1)]) {
        const m = models.find((x) => x.id === id);
        if (!m) continue;
        let i = items.find((x) => x.id === id);
        if (!i)
          items.push(
            (i = {
              id,
              kind: 'model',
              name: m.name,
              tasks: [],
              languages: [],
              bytes: m.bytes,
              approximate: false,
              license: m.license,
              commercial_use: m.commercial_use,
              homepage: m.homepage,
              state: m.state,
              progress: m.progress,
            }),
          );
        if (!i.tasks.includes(task)) i.tasks.push(task);
        if (each && lang && !i.languages.includes(lang)) i.languages.push(lang);
      }
    }
  const python = tier === 'max' || tier === 'standard',
    have = extra.find((x) => x.id === 'python-env')?.state === 'ready';
  const unused = models
    .filter((m) => m.state === 'ready' && !items.some((i) => i.id === m.id))
    .map((m) => m.id);
  return structuredClone({
    tier,
    languages,
    items: [
      ...items,
      ...extra.filter((x) => (x.id === 'python-env' ? python : x.id !== 'uv' || (python && !have))),
    ],
    free_bytes: 230 * 1e9,
    unused,
    defaults,
  });
}
/** Processing options for the demo; the real conditions are judged by the server. */
export function mockOptions(
  models: ModelInfo[],
  saved: AppSettings['models'],
  hw: HardwareInfo,
): ModelOptions {
  const gpu = !!hw.gpus.length,
    tier = saved.tier === 'auto' ? hw.recommended_tier : saved.tier,
    all = (s: AppSettings['models']) => mockPlan(models, [], s, tier, {}).items,
    size = (s: AppSettings['models']) => all(s).reduce((n, i) => n + i.bytes, 0),
    vram = (s: AppSettings['models']) =>
      Math.max(0, ...all(s).map((i) => models.find((m) => m.id === i.id)?.vram_mb ?? 0));
  const of = (
    id: ModelPreset['id'],
    t: ModelTier,
    overrides: Record<string, string>,
    split_backing: boolean,
  ): ModelPreset => {
    const s = { ...saved, tier: t, overrides, split_backing };
    return {
      id,
      tier: t,
      overrides,
      split_backing,
      bytes: t === 'light' ? 1.3e9 : size(s),
      vram_mb: vram(s),
      seconds: null,
      blocked: id === 'best' && !gpu ? { type: 'no_gpu' } : null,
      recommended: id === (gpu ? (hw.recommended_tier === 'max' ? 'best' : 'balanced') : 'fast'),
    };
  };
  const presets = [
    of('fast', gpu ? 'standard' : 'light', gpu ? { separation: 'htdemucs-ft-vocals' } : {}, true),
    of(
      'balanced',
      gpu ? 'standard' : 'light',
      gpu ? {} : { separation: 'melband-roformer-kim-onnx' },
      true,
    ),
    of('best', 'max', {}, true),
  ];
  const same = (p: ModelPreset) =>
    p.tier === tier &&
    p.split_backing === saved.split_backing &&
    JSON.stringify(p.overrides) === JSON.stringify(saved.overrides);
  const choices = Object.fromEntries(
    Object.keys(mockPlan(models, [], saved, tier, {}).defaults)
      .map(
        (k) =>
          [
            k,
            models
              .filter((m) => m.tasks.includes(k))
              .map((m) => ({
                id: m.id,
                name: m.name,
                bytes: m.bytes,
                vram_mb: m.vram_mb,
                blocked:
                  m.id === 'firered-asr2-aed'
                    ? { type: 'vram' as const, need_mb: 16700, have_mb: 12282 }
                    : null,
              })),
          ] as const,
      )
      .filter((x) => x[1].length > 1),
  );
  return structuredClone({
    presets,
    current: presets.find(same)?.id ?? null,
    choices,
    bytes: size(saved),
    vram_mb: vram(saved),
    blocked: null,
  });
}
export const mockExtra = (setup: boolean): PlanItem[] =>
  (
    [
      ['yt-dlp', 'yt-dlp', 24, 'GPL-3.0+'],
      ['ffmpeg', 'FFmpeg', 83, 'LGPL-2.1+'],
      ['js-runtime', 'Deno', 44, 'MIT'],
      ['uv', 'uv', 16, 'Apache-2.0 / MIT'],
      ['python-env', 'Python、PyTorch（CUDA）', 2320, 'PSF-2.0 / BSD-3-Clause'],
    ] as const
  ).map(([id, name, mb, license]) => ({
    id,
    kind: id === 'python-env' ? 'runtime' : 'tool',
    name,
    tasks: [],
    languages: [],
    bytes: mb * 1e6,
    approximate: true,
    license,
    commercial_use: true,
    homepage: 'https://github.com',
    state: setup ? 'missing' : 'ready',
    progress: 0,
  }));
