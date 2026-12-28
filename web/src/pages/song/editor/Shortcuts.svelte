<script lang="ts">
  import { t } from '@/lib/i18n';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { SHEET } from './keys';
  let { open = $bindable(false), simple = false }: { open?: boolean; simple?: boolean } = $props();
  const cap = (k: string) =>
    k === '{wheel}' ? t('editor.keys.wheel') : k === '{drag}' ? t('editor.keys.drag') : k;
</script>

<Sheet bind:open title={t('editor.keys.title')}>
  {#each SHEET.filter((g) => !simple || g.group !== 'note') as g (g.group)}<section>
      <h3>{t(`editor.keys.group.${g.group}`)}</h3>
      <dl>
        {#each g.rows as [keys, text] (text)}<div>
            <dt>{t(`editor.keys.${text}`)}</dt>
            <dd>
              {#each keys as k (k)}<kbd>{cap(k)}</kbd>{/each}
            </dd>
          </div>{/each}
      </dl>
    </section>{/each}
  {#if !simple}<section>
      <h3>{t('editor.legend.title')}</h3>
      <dl class="lg">
        <div>
          <dt>{t('editor.legend.curve')}</dt>
          <dd><i class="curve"></i></dd>
        </div>
        <div>
          <dt>{t('editor.legend.unsure')}</dt>
          <dd><i class="unsure"></i></dd>
        </div>
        <div>
          <dt>{t('editor.legend.free')}</dt>
          <dd><i class="free"></i></dd>
        </div>
        <div>
          <dt>{t('editor.legend.conflict')}</dt>
          <dd><i class="dot"></i></dd>
        </div>
      </dl>
    </section>{/if}
</Sheet>

<style>
  section + section {
    margin-top: 26px;
  }
  h3 {
    font-size: var(--t);
    margin-bottom: 4px;
  }
  dl div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    min-height: 36px;
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    display: flex;
    gap: 5px;
    flex: none;
  }
  kbd {
    font: inherit;
    font-size: var(--t-xs);
    font-weight: 700;
    padding: 1px 9px;
    border: 1px solid var(--fill-3);
    border-radius: 6px;
    white-space: nowrap;
  }
  i {
    width: 42px;
    height: 14px;
    border-radius: 4px;
  }
  .curve {
    height: 2px;
    background: var(--warn);
  }
  .unsure {
    border: 1px dashed var(--ink);
  }
  .free {
    border: 1px solid var(--ink);
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--warn);
  }
</style>
