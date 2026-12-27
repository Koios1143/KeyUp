<script lang="ts">
  import { LogOut, Play, RotateCcw } from '@lucide/svelte';
  import { queue } from '@/app/queue/state.svelte';
  import StatusLine from '@/app/queue/StatusLine.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import Logo from '@/lib/ui/Logo.svelte';
  import { inviteUrl } from '@/pages/room/invite';
  import type { Stage } from '../stage.svelte';
  import Qr from './Qr.svelte';
  import PhoneLink from './PhoneLink.svelte';
  let { stage, onleave }: { stage: Stage; onleave: () => void } = $props();
  let vh = $state(900);
  const q = $derived(room.queue),
    first = $derived(room.next ?? q[0]),
    rest = $derived(q.filter((x) => x !== first)),
    phones = $derived(session.info?.features.phone_remote !== false),
    reachable = $derived(
      phones && !!room.room && !inviteUrl(room.room, session.info, location).onlyHere,
    ),
    last = $derived(stage.lastSung);
</script>

<svelte:window bind:innerHeight={vh} />
<div class={['idle', { qr: phones }]}>
  <section>
    {#if first}
      <p class="dim">{t('stage.idle.next')}</p>
      <h1>{first.song.title}</h1>
      <p class="art cut">
        {[
          first.song.artist,
          first.requested_by ? t('stage.by', { name: first.requested_by.name }) : '',
        ]
          .filter(Boolean)
          .join(t('common.sep.comma'))}
      </p>
      {#if !room.next}<StatusLine q={first} job={queue.jobOf(first)} />{/if}
      <div class="act">
        <span data-primary>
          <Button
            variant="primary"
            disabled={!room.next}
            onclick={() => {
              void stage.unlock();
              room.send({ type: 'play' });
            }}
          >
            <Play size={20} fill="currentColor" />{t('stage.idle.start')}
          </Button>
        </span><Button href="/">{t('stage.idle.choose')}</Button>
      </div>
      {#if q.length > 1}<ol>
          {#each rest.slice(0, 3) as x (x.id)}<li>
              <Cover song={queue.songOf(x)} size={44} /><span class="cut">
                {x.song.title}
              </span><small class="cut dim">{x.requested_by?.name ?? x.song.artist}</small>
            </li>{/each}
        </ol>
        {#if q.length > 4}<p class="dim num">{t('stage.idle.queue', { n: q.length })}</p>{/if}{/if}
    {:else}
      <h1>{t('stage.idle.empty')}</h1>
      <p class="dim">
        {last
          ? t('stage.idle.sung', { title: last.song.title })
          : t(reachable ? 'stage.idle.empty_hint' : 'stage.idle.empty_here')}
      </p>
      <div class="act">
        <span data-primary>
          <Button variant="primary" href="/">{t('stage.idle.choose')}</Button>
        </span>{#if last}<Button onclick={() => stage.again(last)}>
            <RotateCcw size={20} />{t('stage.idle.again')}
          </Button>{/if}
      </div>
    {/if}
    {#if stage.role === 'mirror'}<p class="dim">{t('stage.mirror')}</p>{/if}
  </section>
  {#if phones}<aside>
      <Logo word size={Math.round(Math.min(72, Math.max(26, vh * 0.034)))} /><Qr
      />{#if stage.role === 'host'}<PhoneLink label />{/if}
    </aside>{/if}
  <span class="out">
    <Button variant="ghost" onclick={onleave}><LogOut size={20} />{t('stage.leave')}</Button>
  </span>
</div>

<style>
  .idle {
    position: absolute;
    inset: 0;
    overflow: auto;
    display: grid;
    align-content: safe center;
    align-items: center;
    gap: 48px clamp(32px, 7vw, 160px);
    padding: calc(28px * var(--scale)) clamp(20px, 7vw, 200px);
  }
  .qr {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  section {
    display: grid;
    gap: 12px;
    justify-items: start;
  }
  h1 {
    font-size: clamp(36px, 5.2vw, 150px);
    line-height: 1.12;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .art {
    font-size: var(--t-lg);
    max-width: 100%;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 0 14px;
  }
  ol {
    display: grid;
    gap: 10px;
    width: min(100%, calc(520px * var(--scale)));
  }
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    font-weight: 500;
    max-width: 12em;
  }
  .out {
    position: absolute;
    right: 16px;
    top: 16px;
  }
  @media (max-width: 759px), (max-aspect-ratio: 1) {
    .qr {
      grid-template-columns: minmax(0, 1fr);
      align-content: start;
      padding-top: 88px;
    }
  }
  @media (max-height: 500px) {
    .idle {
      padding-block: 16px;
    }
    h1 {
      font-size: 34px;
    }
    ol {
      display: none;
    }
  }
  aside {
    display: grid;
    gap: calc(22px * var(--scale));
    justify-items: center;
  }
</style>
