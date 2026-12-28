<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Song, type StorageUse, upkeep } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Backup from './Backup.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { groups, part, PARTS, sameDisk } from './storage';
  import { errorText, store } from './store.svelte';
  import TextRow from './TextRow.svelte';

  const s = $derived(store.s!);
  let n = $state(0),
    use = $state.raw<StorageUse | null>(null),
    failed = $state<string | null>(null),
    scanning = $state(false),
    run = 0,
    top = $state.raw<{ song: Song; bytes: number }[]>([]);
  /**
   * Songs taking the most space: the server only has totals by category, so each song's size is the
   * sum of its files in the song list.
   */
  async function count() {
    const me = ++run;
    let sum = 0,
      cursor: string | null | undefined;
    const list: { song: Song; bytes: number }[] = [];
    try {
      do {
        const p = await api.songs({ limit: 200, cursor });
        if (me !== run) return;
        for (const song of p.items) {
          const a = Object.values(song.stems).reduce((x, f) => x + (f?.bytes ?? 0), 0),
            v = (song.video?.bytes ?? 0) + (song.cover?.bytes ?? 0);
          list.push({ song, bytes: a + v });
        }
        sum += p.items.length;
        cursor = p.items.length ? p.next_cursor : null;
      } while (cursor);
      top = list.sort((x, y) => y.bytes - x.bytes).slice(0, 5);
      n = sum;
    } catch {
      /* Without this list, the total usage is still available. */
    }
  }
  async function load() {
    failed = null;
    void count();
    try {
      use = await upkeep.storage();
    } catch (e) {
      failed = errorText(e);
    }
  }
  onMount(() => {
    void load();
    return () => {
      run++;
    };
  });
  async function scan() {
    scanning = true;
    try {
      const r = await upkeep.rescan();
      toast(t('settings.library.scanned', { n: r.songs }));
      void load();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    scanning = false;
  }
  const abs = (v: string) =>
    /^([a-z]:[\\/]|\/|\\\\)/i.test(v) ? null : t('settings.path_invalid');
</script>

<TextRow
  id="path"
  value={s.library_path}
  confirm
  check={abs}
  onsave={(v) =>
    store.save(
      { library_path: v },
      {
        undo: t('settings.library.path_done'),
        errors: { invalid_input: t('settings.path_invalid') },
      },
    )}
/>
<Row id="rescan"><Button busy={scanning} onclick={scan}>{t('settings.library.scan')}</Button></Row>
<Row id="usage" stack>
  {#if failed}<p class="line">
      {t('settings.library.failed', { e: failed })}<Button onclick={load}>
        {t('common.retry')}
      </Button>
    </p>
  {:else if !use}<p class="dim">{t('settings.library.counting')}</p>
  {:else}
    <p class="big num">
      <b>{bytes(use.total)}</b>{#if n}<span>
          {t('settings.library.songs', { n })}
        </span>{/if}{#if use.library_free !== null}<span>
          {t(sameDisk(use) ? 'settings.library.free' : 'settings.library.free_library', {
            size: bytes(use.library_free),
          })}
        </span>{/if}{#if use.data_free !== null && !sameDisk(use)}<span>
          {t('settings.library.free_data', { size: bytes(use.data_free) })}
        </span>{/if}
    </p>
    <ul>
      {#each groups(use) as g (g.id)}<li>
          <span>
            {t(`settings.library.use.${g.id}`)}{#if g.id === 'songs'}<small class="num">
                {PARTS.filter((p) => part(use!, p))
                  .map((p) => `${t(`settings.library.part.${p}`)} ${bytes(part(use!, p))}`)
                  .join(t('common.sep.comma'))}
              </small>{/if}
          </span><span class="num dim">{bytes(g.bytes)}</span>
        </li>{/each}
    </ul>
    {#if top.length > 1}<h4>{t('settings.library.biggest')}</h4>
      <ul>
        {#each top as x (x.song.id)}<li>
            <a class="cut" href="/songs/{x.song.id}">
              {x.song.title}　<span class="dim">{x.song.artist}</span>
            </a><span class="num dim">{bytes(x.bytes)}</span>
          </li>{/each}
      </ul>{/if}
  {/if}
</Row>
<Row id="limit">
  <Stepper
    label={label('limit')}
    min={0}
    max={4000}
    step={(s.import.storage_limit_gb ?? 0) >= 200 ? 100 : 50}
    value={s.import.storage_limit_gb ?? 0}
    format={(v) => (v ? t('settings.library.limit_gb', { n: v }) : t('settings.library.no_limit'))}
    onchange={(v) => store.save({ import: { storage_limit_gb: v || null } })}
  />
</Row>
<Backup />

<style>
  li a {
    line-height: var(--ctl);
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }
  .big {
    margin-bottom: 8px;
  }
  .big {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 18px;
  }
  .big b {
    font-size: var(--t-lg);
    font-weight: 900;
  }
  h4 {
    font-size: var(--t-sm);
    margin: 20px 0 4px;
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 20px;
    min-height: var(--ctl);
  }
  li > :last-child {
    flex: none;
  }
  a:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
