<script lang="ts">
  import type { CardLayout, Profile, Rank as RankId } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import BadgeMark from './card/BadgeMark.svelte';
  import { badgeName } from './card/badges';
  import { tones } from './card/color';
  import { fitName } from './card/name';
  import { patternUrl } from './card/pattern';
  import Rank from './Rank.svelte';

  /**
   * Singer card. `size="stage"` is for introducing singers on the stage, scaling with screen width
   * with an entrance animation; `color` can use the part color instead.
   */
  type Props = {
    profile: Profile;
    layout?: CardLayout;
    size?: 'sm' | 'md' | 'lg' | 'stage';
    color?: string;
    score?: { total: number; rank: RankId } | null;
    animate?: boolean;
  };
  let {
    profile,
    layout,
    size = 'md',
    color,
    score = null,
    animate = size === 'stage',
  }: Props = $props();

  const RATIO: Record<CardLayout, number> = { banner: 3.4, portrait: 1.2, compact: 6 };
  const ROOM: Record<CardLayout, [plain: number, scored: number]> = {
    banner: [8.4, 5.6],
    portrait: [7.2, 7.2],
    compact: [9.6, 6.6],
  };
  const kind = $derived(layout ?? profile.card.layout),
    hue = $derived(color ?? profile.card.color),
    c = $derived(tones(hue));
  const fit = $derived(
      fitName(profile.name, ROOM[kind][score ? 1 : 0], kind === 'compact' ? 1 : 2),
    ),
    title = $derived(badgeName(profile.title));
  let badBanner = $state(false),
    badAvatar = $state(false);
  $effect(() => {
    void profile.banner;
    badBanner = false;
  });
  $effect(() => {
    void profile.avatar;
    badAvatar = false;
  });
  const photo = $derived(!!profile.banner && !badBanner);
</script>

<article
  data-skin="profile-card"
  class={[
    'card',
    kind,
    `s-${size}`,
    { enter: animate, photo, long: fit.scale < 0.95 || fit.lines > 1 },
  ]}
  style:--c={c.base}
  style:--c-ink={c.ink}
  style:--deep={c.deep}
  style:--badge={c.light}
  style:--badge-ink={c.deep}
  style:--fit={fit.scale}
  style:--lines={fit.lines}
>
  {#if photo}<img class="art" src={profile.banner} alt="" onerror={() => (badBanner = true)} />
  {:else}<span
      class="art"
      style:background-image="url('{patternUrl(
        profile.card.pattern,
        hue,
        profile.id,
        RATIO[kind],
      )}')"
    ></span>{/if}
  <span class="shade"></span>
  <span class="ava">
    {#if profile.avatar && !badAvatar}<img
        src={profile.avatar}
        alt=""
        onerror={() => (badAvatar = true)}
      />{:else}<i aria-hidden="true">{[...profile.name.trim()][0]?.toUpperCase() ?? '?'}</i>{/if}
  </span>
  <div class="who">
    <b class="name">{profile.name}</b>
    {#if title}<span class="title cut">{title}</span>{/if}
    <span class="meta">
      <span class="lv">
        {#if profile.role === 'guest'}{t('profile.guest')}{:else}<small>
            {t('profile.lv')}
          </small>{profile.level}{/if}
      </span>
      {#if kind !== 'compact' && size !== 'sm' && !(score && kind === 'portrait')}{#each profile.card.badges.slice(0, 3) as id (id)}<BadgeMark
            {id}
            label={badgeName(id) ?? undefined}
          />{/each}{/if}
    </span>
  </div>
  {#if score}<div class="score" data-skin="score">
      <Rank rank={score.rank} size={0} /><span>{score.total.toFixed(2)}</span>
    </div>{/if}
</article>

<style>
  /*
   * Everything inside uses cqi, so proportions hold as the card scales; small sizes use max() to
   * keep a 14px floor. The stage raises the floor with --floor so it is readable on a TV; other
   * pages leave it unset.
   */
  .card {
    position: relative;
    isolation: isolate;
    container-type: inline-size;
    width: var(--w);
    max-width: 100%;
    overflow: hidden;
    border-radius: clamp(8px, calc(var(--w) * 0.024), 26px);
    background: var(--deep);
    color: #fff;
    text-align: left;
  }
  .banner {
    aspect-ratio: 3.4;
  }
  .compact {
    aspect-ratio: 6;
    border-radius: 8px;
  }
  .portrait {
    aspect-ratio: 0.72;
  }
  .banner.s-sm {
    --w: 300px;
  }
  .banner.s-md {
    --w: 420px;
  }
  .banner.s-lg {
    --w: 640px;
  }
  .banner.s-stage {
    --w: clamp(520px, 44vw, 1800px);
  }
  .portrait.s-sm {
    --w: 170px;
  }
  .portrait.s-md {
    --w: 250px;
  }
  .portrait.s-lg {
    --w: 340px;
  }
  .portrait.s-stage {
    --w: clamp(300px, 21vw, 860px);
  }
  .compact.s-sm {
    --w: 240px;
  }
  .compact.s-md {
    --w: 320px;
  }
  .compact.s-lg {
    --w: 440px;
  }
  .compact.s-stage {
    --w: clamp(420px, 30vw, 1200px);
  }
  .art {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    background-size: cover;
    background-position: right center;
  }
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--deep) 94%, transparent) 40%,
      color-mix(in srgb, var(--deep) 62%, transparent) 62%,
      transparent 84%
    );
  }
  .banner:has(.score) .shade {
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--deep) 94%, transparent) 36%,
      color-mix(in srgb, var(--deep) 55%, transparent) 62%,
      color-mix(in srgb, var(--deep) 78%, transparent) 84%
    );
  }
  .banner.long .shade {
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--deep) 94%, transparent) 50%,
      color-mix(in srgb, var(--deep) 84%, transparent) 78%,
      color-mix(in srgb, var(--deep) 40%, transparent)
    );
  }
  .compact.long .shade {
    background: color-mix(in srgb, var(--deep) 82%, transparent) !important;
  }
  .compact .shade {
    background: color-mix(in srgb, var(--deep) 58%, transparent);
  }
  .ava {
    position: absolute;
    display: block;
    background: var(--c);
    color: var(--c-ink);
    overflow: hidden;
  }
  .ava img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .ava i {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    font-style: normal;
    font-weight: 900;
    line-height: 1;
  }
  .who {
    position: absolute;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 900;
    line-height: 1.12;
    letter-spacing: -0.01em;
    display: -webkit-box;
    -webkit-line-clamp: var(--lines);
    line-clamp: var(--lines);
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    padding-bottom: 0.06em;
  }
  .title {
    color: rgb(255 255 255 / 0.86);
    font-weight: 700;
  }
  .meta {
    display: flex;
    align-items: center;
  }
  .lv {
    font-weight: 900;
    font-size: 1em;
    line-height: 1;
    white-space: nowrap;
  }
  .lv small {
    font-size: max(0.72em, var(--floor, 0px));
    font-weight: 700;
    margin-right: 0.25em;
    opacity: 0.8;
  }
  .score {
    position: absolute;
    display: grid;
    justify-items: end;
    line-height: 1;
    font-weight: 900;
    text-shadow: 0 1px 12px var(--deep);
  }
  .score :global(b) {
    font-size: inherit !important;
  }

  .banner .ava {
    inset: 0 auto 0 0;
    width: 32cqi;
    clip-path: polygon(0 0, 100% 0, 78% 100%, 0 100%);
  }
  .banner .ava i {
    width: 29.5cqi;
  }
  .banner .ava i {
    font-size: 17cqi;
  }
  .banner .who {
    left: 33.5cqi;
    right: 4cqi;
    top: 0;
    bottom: 0;
    justify-content: center;
  }
  .banner:has(.score) .who {
    right: 24cqi;
  }
  .banner .name {
    font-size: max(16px, calc(7.2cqi * var(--fit)));
  }
  .banner .title {
    font-size: max(14px, var(--floor, 0px), 3.5cqi);
    margin-top: 0.1em;
  }
  .banner .meta {
    font-size: max(15px, 5cqi);
    gap: 0.32em;
    margin-top: 0.5em;
  }
  .banner .meta .lv {
    font-size: max(14px, var(--floor, 0px), 4.2cqi);
    margin-right: 0.35em;
  }
  .banner .who > * {
    margin-left: calc(var(--i, 0) * -1.6cqi);
  }
  .banner .title {
    --i: 1;
  }
  .banner .meta {
    --i: 2;
  }
  .banner .score {
    right: 4cqi;
    bottom: 3.6cqi;
    font-size: 12cqi;
    gap: 0.12em;
  }
  .banner .score span {
    font-size: 6cqi;
  }

  .compact .ava {
    inset: 0 auto 0 0;
    width: 18.5cqi;
    clip-path: polygon(0 0, 100% 0, 78.5% 100%, 0 100%);
  }
  .compact .ava i {
    width: 17cqi;
  }
  .compact .ava i {
    font-size: 10cqi;
  }
  .compact .who {
    left: 20.5cqi;
    right: 3cqi;
    inset-block: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-content: center;
    align-items: center;
    column-gap: 3cqi;
  }
  .compact:has(.score) .who {
    right: 28cqi;
  }
  .compact .name {
    font-size: max(14px, var(--floor, 0px), calc(5.6cqi * var(--fit)));
  }
  .compact .title {
    grid-row: 2;
    font-size: max(14px, var(--floor, 0px), 3.4cqi);
  }
  .compact .meta {
    grid-area: 1 / 2 / span 2;
    font-size: max(14px, var(--floor, 0px), 4.4cqi);
  }
  .compact.s-sm .title,
  .compact:has(.score) .meta {
    display: none;
  }
  .compact.s-sm .meta {
    grid-row: 1;
  } /* Center the name when there is no title */
  .compact:not(.s-sm) .who:not(:has(.title)) .name {
    grid-row: 1 / span 2;
  }
  .compact :is(.name, .title) {
    line-height: 1.16;
  }
  .compact .score {
    right: 3cqi;
    inset-block: 0;
    display: flex;
    align-items: center;
    gap: 0.3em;
    font-size: 6.5cqi;
  }
  .compact .score span {
    font-size: 5cqi;
  }

  .portrait .shade {
    background: linear-gradient(
      0deg,
      color-mix(in srgb, var(--deep) 96%, transparent) 26%,
      color-mix(in srgb, var(--deep) 40%, transparent) 42%,
      transparent 52%
    );
  }
  .portrait .art {
    top: auto;
    height: 60%;
  }
  .portrait .ava {
    inset: 0 0 auto;
    height: 88cqi;
    clip-path: polygon(0 0, 100% 0, 100% 76%, 0 100%);
  }
  .portrait .ava i {
    font-size: 52cqi;
    height: 88%;
  }
  .portrait .who {
    left: 7cqi;
    right: 7cqi;
    bottom: 6cqi;
  }
  .portrait .name {
    font-size: max(16px, calc(11.5cqi * var(--fit)));
  }
  .portrait .title {
    font-size: max(14px, 5.8cqi);
  }
  .portrait .meta {
    font-size: max(16px, 9cqi);
    gap: 0.3em;
    margin-top: 0.4em;
  }
  .portrait .meta .lv {
    font-size: max(14px, 7cqi);
    margin-right: auto;
  }
  .portrait .score {
    right: 7cqi;
    bottom: 6.5cqi;
    display: flex;
    align-items: baseline;
    gap: 0.3em;
    font-size: 12cqi;
  }
  .portrait .score span {
    font-size: 8cqi;
  }

  /*
   * Entrance: pull the card open along the slant, then the text settles into place. Only used on
   * the stage.
   */
  .enter {
    animation: open 0.7s var(--ease) both;
  }
  .enter .ava {
    animation: ava 0.8s var(--ease) both;
  }
  .enter .art {
    animation: art 1.3s var(--ease) both;
  }
  .enter .who > *,
  .enter .score {
    animation: text 0.6s var(--ease) both;
    animation-delay: calc(0.22s + var(--i, 0) * 0.07s);
  }
  .enter .score {
    --i: 3;
  }
  @keyframes open {
    from {
      clip-path: polygon(0 0, 10% 0, 0 100%, 0 100%);
    }
    to {
      clip-path: polygon(0 0, 110% 0, 100% 100%, 0 100%);
    }
  }
  @keyframes ava {
    from {
      transform: translateX(-30%);
    }
  }
  @keyframes art {
    from {
      transform: scale(1.12) translateX(3%);
    }
  }
  @keyframes text {
    from {
      transform: translateX(5cqi);
      opacity: 0;
    }
  }
  .portrait.enter {
    animation-name: rise;
  }
  .portrait.enter .ava {
    animation-name: drop;
  }
  @keyframes rise {
    from {
      clip-path: polygon(0 0, 100% 0, 100% 0, 0 10%);
    }
    to {
      clip-path: polygon(0 0, 100% 0, 100% 100%, 0 110%);
    }
  }
  @keyframes drop {
    from {
      transform: translateY(-20%);
    }
  }
  :global(.reduce-motion) .enter,
  :global(.reduce-motion) .enter * {
    animation: none !important;
  }
  @media (prefers-reduced-motion: reduce) {
    .enter,
    .enter :global(*) {
      animation: none !important;
    }
  }
</style>
