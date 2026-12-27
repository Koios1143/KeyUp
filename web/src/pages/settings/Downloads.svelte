<script lang="ts">
  import { Check } from '@lucide/svelte';
  import type { Lang, PlanItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { held, why } from '@/lib/progress';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { action, langNames, noncommercial, purpose, sum, toGet } from './downloads';
  /**
   * The complete list before downloading. It starts only on the primary button; closing changes
   * nothing.
   */
  let {
    open = $bindable(false),
    items,
    languages = [],
    free,
    note,
    onyes,
  }: {
    open?: boolean;
    items: PlanItem[];
    languages?: Lang[];
    free: number;
    note?: string;
    onyes: (ids: string[]) => void;
  } = $props();
  const get = $derived(toGet(items)),
    size = $derived(sum(get)),
    extra = $derived(get.filter((i) => i.kind !== 'model').length),
    models = $derived(get.length - extra),
    full = $derived(size > free);
  /** Items not yet installed come first. */
  const groups = $derived(
    [
      { title: t('settings.dl.models'), list: items.filter((i) => i.kind === 'model') },
      { title: t('settings.dl.tools'), list: items.filter((i) => i.kind !== 'model') },
    ]
      .filter((g) => g.list.length)
      .map((g) => ({
        ...g,
        list: g.list.toSorted((a, b) => Number(a.state === 'ready') - Number(b.state === 'ready')),
      })),
  );
  const about = (i: PlanItem) =>
    i.approximate ? t('settings.dl.about', { size: bytes(i.bytes) }) : bytes(i.bytes);
</script>

<Sheet bind:open title={t('settings.dl.title')}>
  <dl class="num">
    <dt>{t('settings.dl.total')}</dt>
    <dd>
      {get.some((i) => i.approximate)
        ? t('settings.dl.about', { size: bytes(size) })
        : bytes(size)}{#if models && extra}<small>
          {t('settings.dl.counts', { m: models, k: extra })}
        </small>{/if}
    </dd>
    <dt>{t('settings.dl.free')}</dt>
    <dd>{bytes(free)}</dd>
    {#if languages.length}<dt>{t('settings.dl.langs')}</dt>
      <dd>{langNames(languages)}</dd>{/if}
  </dl>
  {#if full}<p class="warn" role="alert">{t('settings.dl.full')}</p>{/if}
  {#if note}<p class="dim">{note}</p>{/if}
  {#each groups as g (g.title)}
    <h3 class="g">{g.title}</h3>
    <ul>
      {#each g.list as i (i.id)}<li class={{ have: i.state === 'ready' }}>
          <div>
            {#if i.homepage}<a href={i.homepage} target="_blank" rel="noreferrer">
                {i.name}
              </a>{:else}<b>{i.name}</b>{/if}
            <p>
              {purpose(i)}{#if i.languages.length}{t('common.sep.open')}{langNames(i.languages)}{t(
                  'common.sep.close',
                )}{/if}
            </p>
            <p>
              {t('settings.dl.licence', {
                name: i.license === 'unspecified' ? t('settings.models.licence_none') : i.license,
              })}{#if noncommercial(i)}<span class="nc">
                  {t('settings.models.noncommercial')}
                </span>{/if}
            </p>
            {#if why(i)}<p class={{ bad: i.state === 'failed' }}>{why(i)}</p>{/if}
          </div>
          <div class="num r">
            {about(i)}{#if i.state === 'ready'}<small class="ok">
                <Check size={16} />{t('settings.dl.have')}
              </small>{:else if i.state === 'downloading'}<small>
                {held(i)
                  ? t('settings.models.checking')
                  : t('settings.models.downloading', { n: Math.round(i.progress * 100) })}
              </small>{:else}<small>
                {i.state === 'failed' ? t('settings.models.failed') : t('settings.dl.not_yet')}
              </small>{/if}
          </div>
        </li>{/each}
    </ul>
  {/each}
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button
      variant="primary"
      disabled={full || !get.length}
      onclick={() => {
        const ids = get.map((i) => i.id);
        open = false;
        onyes(ids);
      }}
    >
      {action(get)}
    </Button>{/snippet}
</Sheet>

<style>
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 4px 20px;
    margin: 4px 0 12px;
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    margin: 0;
    font-weight: 700;
  }
  dd small {
    font-weight: 400;
    font-size: var(--t-xs);
    color: var(--ink-2);
    margin-left: 10px;
  }
  .warn,
  .nc {
    color: var(--warn);
  }
  .warn {
    margin-bottom: 10px;
  }
  h3.g.g {
    font-size: var(--t-md);
    margin: 20px 0 0;
    padding: 0;
    border: 0;
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 18px;
    padding: 12px 0;
    border-top: 1px solid var(--line);
  }
  ul {
    margin-top: 8px;
  }
  li a {
    display: inline-block;
    font-weight: 700;
    text-decoration: underline;
    text-decoration-color: var(--ink-3);
    text-underline-offset: 4px;
    padding: 4px 0;
    overflow-wrap: anywhere;
  }
  li a:hover {
    text-decoration-color: currentColor;
  }
  li p,
  .r small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  li p.bad {
    color: var(--bad);
  }
  .nc {
    margin-left: 12px;
  }
  .r {
    text-align: right;
    padding-top: 4px;
  }
  .r small {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }
  .r .ok {
    color: var(--good);
  }
  .have a {
    color: var(--ink-2);
  }
  @media (max-width: 759px) {
    li a {
      padding: 10px 0;
    }
    .r {
      padding-top: 10px;
    }
  }
</style>
