import { api, type ImportJob } from '@/lib/api';
import { t } from '@/lib/i18n';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { canImport } from './allowed';

/** 等人核對的工作。失敗與取消的留在匯入進度，重試後會再出現。 */
export const waiting = (j: ImportJob) =>
  !!j.review && j.state !== 'failed' && j.state !== 'cancelled';
type Nav = { path: () => string; go: (to: string) => void };
/** 在這些頁面不打斷：演唱、點歌、遙控與單一歌曲。 */
const quiet = (path: string) => /^\/(import|stage|remote|setup|login|r\/|songs\/)/.test(path);

/** 加入歌曲庫前要核對的歌。導覽列的數字也從這裡來，所以不依賴匯入頁的其他狀態。 */
class Reviews {
  private jobs = $state.raw<ImportJob[]>([]);
  private expected = new Set<string>();
  private fresh: ImportJob[] = [];
  private timer?: ReturnType<typeof setTimeout>;
  private nav: Nav | null = null;
  /** 從通知過來時，捲到「需要你確認」。 */ jump = false;
  /** 匯入的人與擁有者可以確認；先加入的在前。 */
  get mine() {
    const id = session.me?.profile.id;
    return id
      ? this.jobs
          .filter((j) => session.isOwner || j.requested_by === id)
          .sort((a, b) => a.created_at - b.created_at)
      : [];
  }
  set(all: ImportJob[]) {
    const old = new Set(this.jobs.map((j) => j.id));
    this.jobs = all.filter(waiting);
    this.jobs.forEach((j) => {
      if (!old.has(j.id)) this.arrived(j);
    });
  }
  put(j: ImportJob) {
    const i = this.jobs.findIndex((x) => x.id === j.id);
    if (!waiting(j)) {
      if (i >= 0) this.jobs = this.jobs.toSpliced(i, 1);
    } else if (i >= 0) this.jobs = this.jobs.with(i, j);
    else {
      this.jobs = [...this.jobs, j];
      this.arrived(j);
    }
  }
  forget(id: string) {
    this.jobs = this.jobs.filter((j) => j.id !== id);
  }
  /** 這個分頁開始的匯入。離開匯入頁後需要核對時，用一則通知帶回去。直接點唱的歌不通知。 */
  expect(j: ImportJob) {
    this.expected.add(j.id);
  }
  private get busy() {
    return !this.nav || quiet(this.nav.path());
  }
  private arrived(j: ImportJob) {
    if (!this.expected.delete(j.id) || this.busy) return;
    this.fresh.push(j);
    clearTimeout(this.timer);
    // 播放清單會連續出現很多首，合成一則。
    this.timer = setTimeout(() => {
      const l = this.fresh.filter((x) => this.jobs.some((y) => y.id === x.id));
      this.fresh = [];
      if (!l.length || this.busy) return;
      toast(
        l.length > 1
          ? t('import.review.notice', { n: l.length })
          : t('import.review.notice_one', { title: l[0].review!.title || l[0].title }),
        'info',
        {
          label: t('import.review.open'),
          run: () => {
            this.jump = true;
            this.nav?.go('/import');
          },
        },
      );
    }, 1500);
  }
  async load() {
    try {
      this.set(await api.imports());
    } catch {
      /* 只影響數字，下次連線再讀 */
    }
  }
  /** 登入後持續更新；回傳停止函式。 */
  watch(nav: Nav): (() => void) | undefined {
    this.nav = nav;
    if (!session.me?.profile.id || !canImport()) {
      this.jobs = [];
      return;
    }
    void this.load();
    const off = [
      socket.on('job', (m) => this.put(m.job)),
      socket.on('welcome', () => void this.load()),
      socket.on('song_removed', (m) => {
        this.jobs = this.jobs.filter((j) => j.song_id !== m.song_id);
      }),
    ];
    return () => {
      off.forEach((f) => f());
      clearTimeout(this.timer);
    };
  }
}
export const reviews = new Reviews();
