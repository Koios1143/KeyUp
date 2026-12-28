import { api, type DownloadPlan, type Lang, type ModelInfo, type PlanItem } from '@/lib/api';

/**
 * What still has to be downloaded to transcribe this language. Empty when a model that can
 * transcribe is already present, whatever its tier.
 */
export function missingToHear(
  plan: Pick<DownloadPlan, 'items'>,
  models: Pick<ModelInfo, 'tasks' | 'state'>[],
  lang: Lang,
): PlanItem[] {
  const asr = `asr.${lang}`;
  if (models.some((m) => m.state === 'ready' && m.tasks.includes(asr))) return [];
  const need = plan.items.filter(
    (i) =>
      i.state !== 'ready' &&
      (i.tasks.includes(asr) || i.tasks.includes('vad') || i.id === 'python-env' || i.id === 'uv'),
  );
  return need.some((i) => i.tasks.includes(asr)) ? need : [];
}

/** Say nothing when it cannot be queried (for example a guest without permission). */
class Listening {
  private known = $state.raw<Partial<Record<Lang, PlanItem[]>>>({});
  private asked = new Set<Lang>();
  need(lang: Lang): PlanItem[] {
    return this.known[lang] ?? [];
  }
  /** Check again every time the panel opens, since a model may have just finished downloading. */
  async look(lang: Lang) {
    if (lang === 'unknown' || this.asked.has(lang)) return;
    this.asked.add(lang);
    try {
      const [plan, models] = await Promise.all([
        api.modelPlan({ languages: [lang] }),
        api.models(),
      ]);
      this.known = { ...this.known, [lang]: missingToHear(plan, models, lang) };
    } catch {
      /* No permission or no connection */
    } finally {
      this.asked.delete(lang);
    }
  }
}
export const listening = new Listening();
