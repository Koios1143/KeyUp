import { api, type DownloadPlan, type Lang, type ModelInfo, type PlanItem } from '@/lib/api';

/** 聽寫這個語言還要下載的項目。已經有能聽寫的模型時是空的，不論等級。 */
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

/** 查不到（例如訪客沒有權限）就不說明。 */
class Listening {
  private known = $state.raw<Partial<Record<Lang, PlanItem[]>>>({});
  private asked = new Set<Lang>();
  need(lang: Lang): PlanItem[] {
    return this.known[lang] ?? [];
  }
  /** 每次打開面板都重新確認，模型可能剛下載好。 */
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
      /* 沒有權限或沒有連線 */
    } finally {
      this.asked.delete(lang);
    }
  }
}
export const listening = new Listening();
