import type { AppSettings, DownloadPlan, ModelInfo, ModelTier, PlanItem, PlanRequest } from '@/lib/api';

type Real = 'max' | 'standard';
const Q17 = 'qwen3-asr-1.7b', Q06 = 'qwen3-asr-0.6b';
/** 示範用的預設模型；真正的清單由伺服器決定。 */
const PICK: Record<Real, Record<string, string[]>> = {
  max: { separation: ['bs-roformer-leap-xe'], 'separation.karaoke': ['bs-roformer-karaoke-anvuew'], 'asr.zh': [Q17], 'asr.ja': [Q17], 'asr.ko': [Q17], 'asr.yue': [Q17], 'asr.nan': ['firered-asr2-aed'], 'asr.en': ['cohere-transcribe-2'], lid: [Q17], 'align.zh': ['mms-fa', 'w2v-bert-lyrics'], 'align.ko': ['mms-fa', 'w2v-bert-lyrics'], 'align.nan': ['mms-fa', 'w2v-bert-lyrics'], 'align.yue': ['mms-fa', 'w2v-bert-lyrics'], 'align.ja': ['mms-fa', 'w2v-bert-lyrics', 'wav2vec2-ja'], 'align.en': ['w2v-bert-lyrics', 'hubert-en', 'mms-fa'], vad: ['firered-vad'], f0: ['rmvpe'], notes: ['game-1.0.3-large'], beats: ['beat-this'] },
  standard: { separation: ['mel-roformer-kim'], 'separation.karaoke': ['bs-roformer-karaoke-anvuew'], 'asr.zh': [Q06], 'asr.ja': [Q06], 'asr.ko': [Q06], 'asr.yue': [Q06], 'asr.nan': [Q06], 'asr.en': ['cohere-transcribe-2-nano'], lid: [Q06], 'align.zh': ['mms-fa'], 'align.ko': ['mms-fa'], 'align.nan': ['mms-fa'], 'align.yue': ['mms-fa'], 'align.ja': ['mms-fa'], 'align.en': ['w2v-bert-lyrics'], vad: ['firered-vad'], f0: ['rmvpe'], notes: ['game-1.0.3-medium'], beats: ['beat-this'] },
};
export function mockPlan(models: ModelInfo[], extra: PlanItem[], saved: AppSettings['models'], best: ModelTier, r: PlanRequest): DownloadPlan {
  const wish = r.tier ?? saved.tier, tier = wish === 'auto' ? best : wish, languages = r.languages ?? saved.languages, over = r.overrides ?? saved.overrides, items: PlanItem[] = [], defaults: Record<string, string> = {};
  if (tier === 'max' || tier === 'standard') for (const [task, usual] of Object.entries(PICK[tier])) {
    const lang = languages.find((l) => task.endsWith(`.${l}`)), each = /^(asr|align)\./.test(task), ids = task === 'lid' && languages.includes('yue') ? ['firered-lid'] : usual;
    if ((each && !lang) || (task === 'separation.karaoke' && !(r.split_backing ?? saved.split_backing))) continue;
    defaults[task] = ids[0];
    for (const id of [over[task] ?? ids[0], ...ids.slice(1)]) {
      const m = models.find((x) => x.id === id); if (!m) continue;
      let i = items.find((x) => x.id === id); if (!i) items.push((i = { id, kind: 'model', name: m.name, tasks: [], languages: [], bytes: m.bytes, approximate: false, license: m.license, commercial_use: m.commercial_use, homepage: m.homepage, state: m.state, progress: m.progress }));
      if (!i.tasks.includes(task)) i.tasks.push(task); if (each && lang && !i.languages.includes(lang)) i.languages.push(lang);
    }
  }
  const python = tier === 'max' || tier === 'standard', have = extra.find((x) => x.id === 'python-env')?.state === 'ready';
  const unused = models.filter((m) => m.state === 'ready' && !items.some((i) => i.id === m.id)).map((m) => m.id);
  return structuredClone({ tier, languages, items: [...items, ...extra.filter((x) => (x.id === 'python-env' ? python : x.id !== 'uv' || (python && !have)))], free_bytes: 230 * 1e9, unused, defaults });
}
export const mockExtra = (setup: boolean): PlanItem[] => ([['yt-dlp', 'yt-dlp', 24, 'GPL-3.0+'], ['ffmpeg', 'FFmpeg', 83, 'LGPL-2.1+'], ['js-runtime', 'Deno', 44, 'MIT'], ['uv', 'uv', 16, 'Apache-2.0 / MIT'], ['python-env', 'Python、PyTorch（CUDA）', 2320, 'PSF-2.0 / BSD-3-Clause']] as const).map(([id, name, mb, license]) => ({ id, kind: id === 'python-env' ? 'runtime' : 'tool', name, tasks: [], languages: [], bytes: mb * 1e6, approximate: true, license, commercial_use: true, homepage: 'https://github.com', state: setup ? 'missing' : 'ready', progress: 0 }));
