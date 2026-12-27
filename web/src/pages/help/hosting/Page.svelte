<script lang="ts">
  import { go, router } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import { words } from '@/lib/i18n/state.svelte';
  import { ConnectionCheck } from '@/lib/net-check';
  import { session } from '@/lib/state/session.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { PICS, WAYS, type Way } from './ways';

  const asked = $derived(router.query.get('way') as Way),
    way = $derived<Way>(WAYS.includes(asked) ? asked : 'link');
  /**
   * The tunnel has to point at the port this host usually uses; when viewed on the host, that is
   * the current port.
   */
  const local = $derived(
    session.info?.urls.find((u) => u.includes('//localhost')) ??
      `http://localhost:${/^\d+$/.test(location.port) ? location.port : 7800}`,
  );
  const steps = $derived(
    t(`link.help.${way}`, { url: local })
      .split('\n')
      .map((text, i) => ({ text, pic: PICS[way][i] })),
  );
</script>

<svelte:head><title>{t('link.help.title')}</title></svelte:head>
<main class="page">
  <h1>{t('link.help.title')}</h1>
  <Segmented
    label={t('link.help.way')}
    value={way}
    options={WAYS.map((w) => ({ value: w, label: t(`link.help.ways.${w}`) }))}
    onchange={(v) => go(`/help/hosting?way=${v}`, true)}
  />
  <p class="who">{t(`link.help.who.${way}`)}</p>
  <ol class={{ three: steps.length === 3 }}>
    {#each steps as s, i (`${way}${i}`)}<li>
        <p><b class="num" aria-hidden="true">{i + 1}</b><span>{s.text}</span></p>
        {#if s.pic}<img
            src="/help/{words.id}/{s.pic.id}.webp"
            width={s.pic.w}
            height={s.pic.h}
            alt={t(`link.help.pic.${s.pic.id}`)}
            loading="lazy"
          />{/if}
      </li>{/each}
  </ol>
  <p class="dim note">{t(`link.help.${way}_note`)}</p>
  <section>
    <h2>{t('link.help.more')}</h2>
    <dl>
      <dt>{t('link.help.upload')}</dt>
      <dd>{t('link.help.upload_h')}</dd>
      <dt>{t('link.help.voice')}</dt>
      <dd>{t('link.help.voice_h')}</dd>
      <dt>{t('link.help.trouble')}</dt>
      <dd>
        {t('link.help.trouble_h')}
        <div class="check"><ConnectionCheck /></div>
      </dd>
    </dl>
  </section>
</main>

<style>
  h1 {
    margin-bottom: 24px;
  }
  .who {
    margin-top: 24px;
    font-size: var(--t-lg);
    max-width: 46ch;
    text-wrap: pretty;
  }
  ol {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 420px), 1fr));
    gap: 40px 48px;
    margin-top: 36px;
  }
  @media (min-width: 1100px) {
    .three {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  li {
    display: grid;
    grid-template-rows: auto 1fr;
    gap: 16px;
    align-content: start;
  }
  li p {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 14px;
    align-items: baseline;
    text-wrap: pretty;
  }
  li b {
    font-size: calc(28px * var(--scale));
    font-weight: 900;
    line-height: 1;
  }
  img {
    width: 100%;
    height: auto;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    align-self: start;
  }
  section {
    margin-top: 56px;
  }
  .note {
    margin-top: 28px;
    max-width: 70ch;
    text-wrap: pretty;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(0, 260px) minmax(0, 1fr);
    gap: 0 40px;
    margin-top: 16px;
  }
  dt,
  dd {
    padding: 16px 0;
    border-top: 1px solid var(--line);
  }
  dt {
    font-weight: 700;
  }
  dd {
    max-width: 70ch;
    color: var(--ink-2);
    text-wrap: pretty;
  }
  .check {
    margin-top: 14px;
    color: var(--ink);
  }
  @media (max-width: 759px) {
    dl {
      grid-template-columns: minmax(0, 1fr);
    }
    dd {
      padding-top: 0;
      border: 0;
    }
    dt {
      padding-bottom: 6px;
    }
  }
</style>
