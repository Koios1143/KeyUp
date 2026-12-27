import { api, type ImportJob } from '@/lib/api';
import { t } from '@/lib/i18n';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { canImport } from './allowed';

/**
 * Jobs waiting for someone to check. Failed and cancelled ones stay in import progress and reappear
 * after a retry.
 */
export const waiting = (j: ImportJob) =>
  !!j.review && j.state !== 'failed' && j.state !== 'cancelled';
type Nav = { path: () => string; go: (to: string) => void };
/** Do not interrupt on these pages: singing, requesting songs, the remote and single songs. */
const quiet = (path: string) => /^\/(import|stage|remote|setup|login|r\/|songs\/)/.test(path);

/**
 * Songs to check before they are added to the library. The number in the navigation bar also comes
 * from here, so it does not depend on other state of the import page.
 */
class Reviews {
  private jobs = $state.raw<ImportJob[]>([]);
  private expected = new Set<string>();
  private fresh: ImportJob[] = [];
  private timer?: ReturnType<typeof setTimeout>;
  private nav: Nav | null = null;
  /** When arriving from the notification, scroll to "Needs your confirmation". */
  jump = false;
  /** The importer and the owner can confirm; earliest added first. */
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
  /**
   * Imports started by this tab. If checking is needed after leaving the import page, one
   * notification leads back. Songs requested to sing right away are not announced.
   */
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
    // A playlist produces many songs in a row, so combine them into one notification.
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
      /* Affects only the number; read again on the next connection */
    }
  }
  /** Keep updating after sign-in; returns a stop function. */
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
