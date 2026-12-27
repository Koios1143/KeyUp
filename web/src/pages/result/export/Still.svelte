<script lang="ts">
  import { ImageDown } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import type { Still } from '@/lib/take/settings';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Group from './Group.svelte';
  /** Save the current preview frame as an image. */
  let {
    session: s,
    disabled = false,
    make,
  }: { session: TakeSession; disabled?: boolean; make: (type: Still) => Promise<void> } = $props();
  let busy = $state(false);
  async function save() {
    if (busy) return;
    busy = true;
    try {
      await make(s.choices.still);
    } catch (e) {
      console.error('still', e);
      toast(t('take.still_failed'), 'bad');
    } finally {
      busy = false;
    }
  }
</script>

<Group title={t('take.still')}>
  <p>{t('take.still_hint')}</p>
  <div>
    <Segmented
      label={t('take.format')}
      options={[
        { value: 'png', label: 'PNG' },
        { value: 'jpeg', label: 'JPEG' },
      ]}
      value={s.choices.still}
      onchange={(still) => s.choose({ still })}
    /><Button {disabled} {busy} onclick={save}>
      <ImageDown size={20} />{t('take.still_save')}
    </Button>
  </div>
</Group>

<style>
  p {
    margin-bottom: 14px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
</style>
