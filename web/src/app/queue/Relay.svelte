<!-- How two or more people sing: together or relay, and how a relay divides the lines. -->
<script lang="ts">
  import { ListChecks } from '@lucide/svelte';
  import type { Relay, RelayOrder, SingerSlot, Song } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Assign from './Assign.svelte';
  import { lastCast } from './last';

  type Props = {
    song: Pick<Song, 'id' | 'title'> & Partial<Song>;
    singers: SingerSlot[];
    relay: Relay | null;
    disabled?: boolean;
    /** Cannot be reassigned after singing starts */
    locked?: boolean;
    note?: string;
    onchange: (r: Relay | null) => void;
  };
  let { song, singers, relay, disabled = false, locked = false, note, onchange }: Props = $props();
  const ORDERS: RelayOrder[] = ['line', 'section', 'random', 'custom'],
    able = $derived(
      song.mode !== 'simple' && (!song.readiness || song.readiness.lyrics || !!song.away),
    );
  let assigning = $state(false);
  const mode = (v: string) => {
    if ((v === 'relay') === !!relay) return;
    onchange(v === 'relay' ? { order: lastCast().order ?? 'line', plan: '' } : null);
  };
  // Choosing "custom" opens the line list directly; without lyrics to show, start by switching
  // singer every line
  const order = (v: RelayOrder) => {
    onchange({ order: v, plan: '' });
    if (v === 'custom' && song.readiness?.lyrics) assigning = true;
  };
</script>

{#if locked}{#if relay}<p class="set">
      <b>{t('queue.cast.relay')}{t('common.sep.comma')}{t(`queue.cast.orders.${relay.order}`)}</b>
    </p>
    <p>{t('queue.cast.locked')}</p>{/if}
{:else if singers.length > 1}
  <fieldset {disabled}>
    {#if able}<Segmented
        label={t('queue.cast.mode')}
        value={relay ? 'relay' : 'together'}
        options={[
          { value: 'together', label: t('queue.cast.together') },
          { value: 'relay', label: t('queue.cast.relay') },
        ]}
        onchange={mode}
      />{/if}
    <p>
      {!able
        ? t('queue.cast.no_lyrics')
        : relay
          ? t('queue.cast.relay_hint')
          : t((song.parts ?? 1) > 1 ? 'queue.cast.duet_hint' : 'queue.cast.together_hint')}
    </p>
    {#if able && relay}
      <div class="orders">
        <Segmented
          label={t('queue.cast.order')}
          value={relay.order}
          options={ORDERS.map((value) => ({ value, label: t(`queue.cast.orders.${value}`) }))}
          onchange={order}
        />
      </div>
      {#if relay.order === 'custom' && song.readiness?.lyrics}<div>
          <Button onclick={() => (assigning = true)}>
            <ListChecks size={20} />{t('queue.cast.assign')}
          </Button>
        </div>{/if}
    {/if}
    {#if relay && note}<p>{note}</p>{/if}
  </fieldset>
  {#if relay && song.readiness?.lyrics}<Assign
      bind:open={assigning}
      id={song.id}
      title={song.title}
      {singers}
      plan={relay.plan}
      onchange={(plan) => onchange({ order: 'custom', plan })}
    />{/if}
{/if}

<style>
  fieldset {
    display: grid;
    justify-items: start;
    gap: 10px;
    border: 0;
    margin: 16px 0 0;
    padding: 0;
    min-width: 0;
  }
  fieldset:disabled {
    opacity: 0.5;
  }
  .set {
    margin-top: 16px;
    color: var(--ink);
  }
  @media (max-width: 420px) {
    .orders :global(label) {
      padding: 0 11px;
    }
  }
  p {
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
</style>
