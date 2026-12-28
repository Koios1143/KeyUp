<!--
  Information of a song from the web. Not processed yet, so there is no difficulty, vocal range or
  preview, only the video's own data.
-->
<script lang="ts">
  import { ExternalLink } from '@lucide/svelte';
  import type { SearchHit } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import StatusLine from '@/app/queue/StatusLine.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import Action from './Action.svelte';
  import { listFacts, pageOf, siteName, siteOf } from '../import/servers.svelte';
  import { online } from './online.svelte';

  let {
    hit: h,
    onadd,
    main = true,
    title = $bindable(),
  }: {
    hit: SearchHit;
    onadd: () => void;
    /** The main action goes here; on desktop it is at the bottom right */
    main?: boolean;
    title?: HTMLElement;
  } = $props();
  const spot = $derived(online.spot(h)),
    long = $derived(online.why(h)),
    page = $derived(pageOf(h));
  const facts = $derived(
    [
      siteName(siteOf(h)),
      ...listFacts(h),
      h.album,
      h.duration_ms ? clock(h.duration_ms) : '',
      h.views
        ? t('import.views', {
            n: new Intl.NumberFormat(lang(), { notation: 'compact' }).format(h.views),
          })
        : '',
    ].filter(Boolean),
  );
</script>

<article>
  <h1 bind:this={title}>{h.title}</h1>
  {#if h.uploader}<p class="by">{h.uploader}</p>{/if}
  <p class="facts num">
    {#each facts as f (f)}<span>{f}</span>{/each}
  </p>
  {#if long}<p class="note warn">{long}</p>
  {:else if spot}<div class="note" role="status">
      {#if spot.at}<b class="num">{t('order.nth', { n: spot.at })}</b><StatusLine
          q={spot.item}
          job={online.jobFor(spot)}
        />{:else}{t('order.playing')}{/if}
    </div>
  {:else if h.song_id}<p class="note">{t('import.in_library')}</p>
  {:else if !h.list}<p class="note">{t('order.web_note')}</p>{/if}
  <div class="act">
    {#if main}<Action
        later
        disabled={spot?.at === 0 || online.busy(h) || !!long}
        label={spot
          ? spot.at
            ? t('order.nth', { n: spot.at })
            : t('order.playing')
          : online.verb(h)}
        onclick={onadd}
      />{/if}
    {#if page}<Button variant="ghost" href={page}>
        <ExternalLink size={20} />{t('songs.web.open', { p: siteName(siteOf(h)) })}
      </Button>{/if}
  </div>
</article>

<style>
  article {
    max-width: calc(620px * var(--scale));
    text-shadow: 0 1px 18px rgb(0 0 0 / 0.5);
  }
  h1 {
    font-size: clamp(26px, calc(3.2vw * var(--scale)), calc(50px * var(--scale)));
    line-height: 1.16;
    letter-spacing: -0.02em;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
    overflow-wrap: anywhere;
  }
  .by {
    font-size: calc(22px * var(--scale));
    font-weight: 700;
    margin-top: 10px;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    margin-top: 12px;
    color: var(--ink-2);
  }
  .note {
    position: relative;
    max-width: 34em;
    margin-top: 18px;
    padding-bottom: 8px;
  }
  .warn {
    color: var(--warn);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
  }
  @media (min-width: 760px) and (max-height: 520px) {
    .facts {
      display: none;
    }
    h1 {
      font-size: 24px;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }
    .by {
      font-size: var(--t);
      margin-top: 2px;
    }
    .note,
    .act {
      margin-top: 8px;
    }
  }
</style>
