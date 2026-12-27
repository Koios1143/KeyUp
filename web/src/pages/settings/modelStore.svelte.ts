import {
  api,
  type DownloadPlan,
  type HardwareInfo,
  type ModelInfo,
  type ModelOptions,
} from '@/lib/api';
import { errorText } from './store.svelte';

/** 硬體、模型清單與目前設定需要的項目。有下載進行時每 1.5 秒更新一次。 */
class Models {
  hw = $state.raw<HardwareInfo | null>(null);
  hwError = $state<string | null>(null);
  list = $state.raw<ModelInfo[] | null>(null);
  listError = $state<string | null>(null);
  plan = $state.raw<DownloadPlan | null>(null);
  options = $state.raw<ModelOptions | null>(null);
  private timer?: ReturnType<typeof setTimeout>;
  private users = 0;
  get busy() {
    return [...(this.list ?? []), ...(this.plan?.items ?? [])].some(
      (m) => m.state === 'downloading',
    );
  }
  /** 元件使用期間保持更新；回傳停止函式。 */
  use() {
    this.users++;
    this.hardware();
    return () => {
      if (!--this.users) clearTimeout(this.timer);
    };
  }
  async hardware() {
    this.hwError = null;
    try {
      this.hw = await api.hardware();
    } catch (e) {
      this.hwError = errorText(e);
    }
  }
  /** 設定變更後 `choices` 要重新計算。 */
  async refresh(choices = false) {
    clearTimeout(this.timer);
    try {
      const [list, plan, options] = await Promise.all([
        api.models(),
        api.modelPlan(),
        choices ? api.modelOptions() : null,
      ]);
      this.list = list;
      this.plan = plan;
      if (options) this.options = options;
      this.listError = null;
    } catch (e) {
      this.listError = errorText(e);
    }
    clearTimeout(this.timer);
    if (this.users && this.busy) this.timer = setTimeout(() => this.refresh(), 1500);
  }
  async install(ids: string[]) {
    try {
      await api.installModels(ids);
    } finally {
      await this.refresh();
    }
  }
  async stop(id: string) {
    await api.stopDownload(id);
    await this.refresh();
  }
  async remove(...ids: string[]) {
    try {
      for (const id of ids) await api.deleteModel(id);
    } finally {
      await this.refresh();
    }
  }
}
export const models = new Models();
