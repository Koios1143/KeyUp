<script lang="ts">
  import { Copy, Share2 } from '@lucide/svelte';
  import type { Room } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { inviteUrl, mayRenew } from './invite';
  import { qrPath } from './qr';
  import Friends from '@/lib/link/Friends.svelte';
  import { isOnline } from '@/lib/rtc/topology';
  import Renew from './Renew.svelte';

  let { room }: { room: Room } = $props();
  const link = $derived(inviteUrl(room, session.info, location)),
    code = $derived(qrPath(link.url)),
    short = $derived(link.url.replace(/^https?:\/\//, ''));
  /**
   * Only online rooms invite outside people; with a custom URL already set up there is no need to
   * create a link.
   */
  const outside = $derived(isOnline(room) && !session.info?.own_url);
  /** Without HTTPS the browser provides no clipboard API, so copy by selecting the text. */
  async function copy() {
    let ok = false;
    try {
      await navigator.clipboard.writeText(link.url);
      ok = true;
    } catch {
      const a = document.createElement('textarea');
      a.value = link.url;
      a.style.cssText = 'position:fixed;opacity:0';
      document.body.append(a);
      a.select();
      ok = document.execCommand('copy');
      a.remove();
    }
    toast(ok ? t('room.copied') : t('room.copy_failed'), ok ? 'info' : 'bad');
  }
  const share = () =>
    navigator
      .share({
        title: room.name,
        text: t('room.share_text', { name: room.name, code: room.code }),
        url: link.url,
      })
      .catch(() => {});
</script>

<div class="invite">
  <svg
    viewBox="0 0 {code.size} {code.size}"
    role="img"
    aria-label="{t('room.scan')}{t('common.sep.colon')}{link.url}"
    shape-rendering="crispEdges"
  >
    <rect width={code.size} height={code.size} fill="#fff" /><path d={code.d} fill="#000" />
  </svg>
  <div>
    <p>{t('room.scan')}</p>
    <p class="code num" aria-label="{t('room.code')} {[...room.code].join(' ')}">{room.code}</p>
    <p class="url dim">{short}</p>
    {#if link.onlyHere}<p class="warn">
        {t('room.link_local_only')}{#if session.isOwner}
          <a href="/settings/network?f=lan">{t('common.settings')}</a>{/if}
      </p>{:else if outside && link.reach === 'home'}<p class="warn">
        {t('link.friends.home')}{#if !session.isOwner}
          {t('link.friends.ask_owner')}{/if}
      </p>{/if}
    <div class="act">
      <Button onclick={copy}>
        <Copy size={20} />{t('room.copy')}
      </Button>{#if 'share' in navigator}<IconButton label={t('room.share')} onclick={share}>
          <Share2 size={20} />
        </IconButton>{/if}{#if mayRenew(room, session.me?.profile, location.hostname)}<Renew
          code={room.code}
        />{/if}
    </div>
  </div>
  {#if outside && session.isOwner}<div class="friends"><Friends /></div>{/if}
</div>

<style>
  .invite {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 20px clamp(20px, 3vw, 40px);
  }
  svg {
    width: clamp(148px, 17vw, calc(232px * var(--scale)));
    height: auto;
    aspect-ratio: 1;
    border-radius: var(--radius);
    flex: none;
  }
  .code {
    font-size: clamp(40px, 5.4vw, calc(72px * var(--scale)));
    font-weight: 900;
    line-height: 1.1;
    letter-spacing: 0.02em;
  }
  .url {
    font-size: var(--t-sm);
    overflow-wrap: anywhere;
    user-select: all;
  }
  .warn {
    color: var(--warn);
    font-size: var(--t-sm);
    margin-top: 6px;
  }
  .warn a {
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 14px;
  }
  .friends {
    grid-column: 1 / -1;
  }
  @media (max-width: 480px) {
    .invite {
      gap: 18px;
      align-items: start;
    }
    svg {
      width: 132px;
    }
    .code {
      font-size: 36px;
    }
    .url {
      font-size: 14px;
    }
    .act {
      margin-top: 8px;
    }
  }
</style>
