<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import { type AudioStatus, upkeep } from '@/lib/api';
  import type { MicConfig } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { fullFx } from '@/lib/ui/voice-fx/fx';
  import VoiceFxPanel from '@/lib/ui/voice-fx/VoiceFxPanel.svelte';
  import { type Holder, holders } from './mics';
  import { party } from './party.svelte';

  /**
   * Volume and effects of each microphone on the host. Guests see only their own and unused ones;
   * online rooms have no shared microphones, so this is hidden.
   */
  let picked = $state<string | null>(null),
    mine = $state<{ id: string; v: number } | null>(null),
    late: ReturnType<typeof setTimeout> | undefined,
    end: ReturnType<typeof setTimeout> | undefined,
    sent = 0;
  const me = $derived(room.room?.members.find((m) => m.id === room.memberId) ?? null),
    list = $derived(holders(room.room, me, party.can)),
    open = $derived(
      picked ?? list.find((x) => x.mine)?.mic.id ?? (list.length === 1 ? list[0].mic.id : ''),
    );
  // Whether effects are audible in the room depends on the host's monitoring method. It is reread
  // on every expand so that changes to the host settings are picked up; if it cannot be read,
  // nothing is restricted.
  let audio = $state.raw<AudioStatus | null>(null);
  $effect(() => {
    if (open)
      upkeep.audioStatus().then(
        (a) => {
          audio = a;
        },
        () => {},
      );
  });
  const monitor = $derived(
    !audio ? undefined : (audio.monitor ?? (audio.voice_change_audible ? 'software' : 'hardware')),
  );
  const db = (v: number) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v)} dB`;
  function gain(m: MicConfig, v: number) {
    mine = { id: m.id, v };
    clearTimeout(late);
    clearTimeout(end);
    const go = () => {
      sent = performance.now();
      room.send({ type: 'set_mic_gain', mic_id: m.id, gain_db: v });
    };
    if (performance.now() - sent > 60) go();
    else late = setTimeout(go, 60);
    end = setTimeout(() => (mine = null), 900);
  }
  const take = (x: Holder) => {
    const id = session.me?.profile.id ?? me?.profile?.id;
    if (id) {
      room.send({ type: 'assign_mic', mic_id: x.mic.id, profile_id: id });
      picked = x.mic.id;
    }
  };
</script>

{#if list.length}
  <section>
    <h2>{t('remote.mics.title')}</h2>
    {#each list as x (x.mic.id)}{const on = $derived(open === x.mic.id && x.can)}
      <div class="mic">
        <div class="top">
          <button
            type="button"
            class="head"
            disabled={!x.can}
            aria-expanded={x.can ? on : undefined}
            onclick={() => (picked = on ? '' : x.mic.id)}
          >
            {#if x.who}<Avatar profile={x.who} size={36} />{/if}<span>
              <b class="cut">{x.mic.label}</b><small class="cut">
                {x.mine
                  ? t('remote.mics.mine')
                  : x.who
                    ? t('remote.mics.used', { name: x.who.name })
                    : t('remote.mics.free')}
              </small>
            </span>{#if x.can}<ChevronDown size={20} />{/if}
          </button>
          {#if !x.who && me?.profile && !list.some((y) => y.mine)}<Button onclick={() => take(x)}>
              {t('remote.mics.take')}
            </Button>{/if}
          {#if x.mine && x.mic.profile_id === me?.profile?.id && x.mic.device_id !== 'external'}<Button
              variant="ghost"
              onclick={() => room.send({ type: 'assign_mic', mic_id: x.mic.id, profile_id: null })}
            >
              {t('remote.mics.give')}
            </Button>{/if}
        </div>
        {#if on}<div class="body">
            <Slider
              label={t('remote.mics.gain')}
              min={-24}
              max={24}
              step={1}
              value={mine?.id === x.mic.id ? mine.v : x.mic.gain_db}
              format={db}
              oninput={(v) => gain(x.mic, v)}
            /><VoiceFxPanel
              compact
              {monitor}
              value={fullFx(x.mic.fx)}
              onchange={(fx) => room.send({ type: 'set_mic_fx', mic_id: x.mic.id, fx })}
            />
          </div>{/if}
      </div>
    {/each}
  </section>
{/if}

<style>
  .mic + .mic {
    border-top: 1px solid var(--line);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 64px;
    text-align: left;
  }
  .head span {
    flex: 1;
  }
  b,
  small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .head > :global(svg) {
    transition: transform 0.2s var(--ease);
    flex: none;
  }
  .head[aria-expanded='true'] > :global(svg) {
    transform: rotate(180deg);
  }
  .body {
    display: grid;
    gap: 14px;
    padding: 2px 0 20px;
  }
</style>
