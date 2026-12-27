<script lang="ts" module>
  const HIDE = 'kara_sound_line';
  let hidden = $state(
    (() => {
      try {
        return sessionStorage.getItem(HIDE) === '1';
      } catch {
        return false;
      }
    })(),
  );
  /** Whether to explain on the stage that the sound is not on this device. */
  export const tells = () => !hidden && room.online && !!room.room && soundElsewhere();
</script>

<script lang="ts">
  import { X } from '@lucide/svelte';
  import { hostName } from '@/lib/state/where.svelte';
  import { listen } from '@/app/queue/sound.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { single } from '@/lib/state/session.svelte';
  import { soundElsewhere } from '@/lib/state/where.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';

  function here() {
    const c = room.current ?? room.next,
      s = c?.song;
    void listen.here(
      s
        ? {
            song: { id: s.id, title: s.title, away: s.away },
            key: room.current ? (room.transport?.key ?? c.key) : c.key,
          }
        : {},
    );
  }
  function hide() {
    hidden = true;
    try {
      sessionStorage.setItem(HIDE, '1');
    } catch {
      /* Private browsing */
    }
  }
</script>

<div class="where">
  <span class="cut">{t('room.sound.line', { name: hostName() })}</span>{#if !single()}<button
      type="button"
      onclick={here}
    >
      {t('room.sound.go')}
    </button>{/if}<IconButton label={t('common.close')} onclick={hide}><X size={18} /></IconButton>
</div>

<style>
  .where {
    display: flex;
    align-items: center;
    min-width: 0;
    font-size: var(--t);
    color: var(--ink-2);
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.7);
  }
  .cut {
    min-width: 0;
  }
  button {
    flex: none;
    min-height: 44px;
    padding: 0 12px;
    color: var(--ink);
    font-weight: 700;
    white-space: nowrap;
  }
  button:hover {
    text-decoration: underline;
    text-underline-offset: 0.3em;
  }
</style>
