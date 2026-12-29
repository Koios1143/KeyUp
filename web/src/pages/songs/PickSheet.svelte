<script lang="ts">
  import { LoaderCircle } from '@lucide/svelte';
  import { queue } from '@/app/queue/state.svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Tools from '../import/Tools.svelte';
  import { imports as im } from '../import/store.svelte';
  import { siteName, siteOf } from '../import/servers.svelte';
  import { pick } from './pick.svelte';
  import type { SearchHit } from '@/lib/api';

  /**
   * For a whole playlist, check songs first and then add. Once the limit is reached, no others can
   * be checked.
   */
  const sending = $derived(pick.phase === 'sending'),
    left = $derived(queue.left),
    tight = $derived(left !== null && (pick.atOnce === null || left < pick.atOnce));
  const about = (h: SearchHit) =>
    [
      h.song_id ? t('order.list.in_library') : siteName(siteOf(h)),
      h.duration_ms ? clock(h.duration_ms) : '',
    ].filter(Boolean);
  const bad = (e: Event) => ((e.currentTarget as HTMLElement).style.visibility = 'hidden');
  $effect(() => {
    if (!pick.shown) pick.close();
  });
</script>

<Sheet bind:open={pick.shown} title={t('order.list.title')}>
  {#if im.need.length}<Tools />{/if}
  {#if pick.phase === 'reading'}<p class="wait" role="status">
      <LoaderCircle class="spin" size={20} aria-hidden="true" />{t('order.list.reading')}
    </p>
  {:else if !pick.hits.length}<p>{pick.why}</p>
    <div class="again"><Button onclick={() => pick.again()}>{t('common.retry')}</Button></div>
  {:else}
    <div class="top">
      <p>
        {left === 0
          ? t('order.left_none')
          : tight
            ? t('order.list.limit_left', { n: left! })
            : pick.atOnce !== null
              ? t('order.list.limit', { n: pick.atOnce })
              : ''}
      </p>
      <b class="num">{t('common.songs_count', { n: pick.hits.length })}</b>
    </div>
    {#if pick.why}<p class="err" role="alert">{pick.why}</p>{/if}
    <ul aria-label={t('order.list.title')}>
      {#each pick.hits as h (h.url)}{const on = $derived(pick.picked.has(h.url)),
          off = $derived(pick.off(h))}
        <li class={{ off: !on && (!!off || pick.full) }}>
          <label>
            <input
              type="checkbox"
              checked={on}
              disabled={sending || (!on && (!!off || pick.full))}
              onchange={() => pick.toggle(h)}
            />
            <span class="pic">
              {#if h.thumbnail}<img
                  src={h.thumbnail}
                  alt=""
                  loading="lazy"
                  referrerpolicy="no-referrer"
                  onerror={bad}
                />{/if}
            </span>
            <span class="tx">
              <b>{h.title}</b><small class="num">
                {#if off}<span class="why">{off}</span>{:else}{#each about(h) as a (a)}<span>
                      {a}
                    </span>{/each}{/if}
              </small>
            </span>
          </label>
        </li>
      {/each}
    </ul>
  {/if}
  {#snippet footer()}<div class="foot">
      <p class="num" role="status">
        {pick.max === null
          ? t('order.list.picked_free', { n: pick.picked.size })
          : t('order.list.picked', { n: pick.picked.size, m: pick.max })}
      </p>
      <Button
        variant="primary"
        busy={sending}
        disabled={!pick.picked.size}
        onclick={() => pick.send()}
      >
        {t('order.list.add')}
      </Button>
    </div>{/snippet}
</Sheet>

<style>
  .wait {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 24px 0;
    color: var(--ink-2);
  }
  .again {
    margin-top: 14px;
  }
  .err {
    margin: 0 0 8px;
    color: var(--bad);
    font-size: var(--t-sm);
  }
  .top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 10px;
  }
  .top p {
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  .top b {
    white-space: nowrap;
  }
  li {
    content-visibility: auto;
    contain-intrinsic-size: auto 72px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 72px;
    padding: 8px 0;
    cursor: pointer;
  }
  .off label {
    cursor: default;
  }
  .off .pic,
  .off .tx b {
    opacity: 0.4;
  }
  input {
    flex: none;
    width: 22px;
    height: 22px;
    margin: 0;
    accent-color: var(--accent);
  }
  .off input,
  .off small span:not(.why) {
    opacity: 0.4;
  }
  .pic {
    flex: none;
    width: 56px;
    height: 56px;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--fill-2);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .tx {
    flex: 1;
    min-width: 0;
  }
  b {
    font-weight: 700;
  }
  .tx b {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  small {
    display: flex;
    gap: 12px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .why {
    color: var(--warn);
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    width: 100%;
  }
  .foot p {
    font-weight: 700;
  }
</style>
