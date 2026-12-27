<script lang="ts" module>
  export const RULES = [
    'can_skip',
    'can_insert',
    'can_reorder',
    'can_control',
    'can_sing',
    'can_clear',
    'can_lock',
    'can_once',
    'can_import',
  ] as const;
</script>

<script lang="ts">
  import type { PartyLevel, PartySettings } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { hint, label } from './sections';
  /** Who can use each operation. Levels further right include the people to the left. */
  let {
    party,
    onchange,
  }: { party: PartySettings; onchange: (rule: (typeof RULES)[number], level: PartyLevel) => void } =
    $props();
  const LEVELS: PartyLevel[] = ['owner', 'members', 'everyone'];
</script>

<table>
  <thead>
    <tr>
      <td></td>{#each LEVELS as l (l)}<th scope="col">{t(`settings.party.level.${l}`)}</th>{/each}
    </tr>
  </thead>
  <tbody>
    {#each RULES as r (r)}
      <tr id="s-{r}">
        <th scope="row"><b id="l-{r}">{label(r)}</b><small>{hint(r)}</small></th>
        {#each LEVELS as l (l)}<td>
            <label>
              <input
                type="radio"
                name="rule-{r}"
                aria-label="{label(r)}{t('common.sep.colon')}{t(`settings.party.level.${l}`)}"
                checked={party[r] === l}
                onchange={() => onchange(r, l)}
              />
            </label>
          </td>{/each}
      </tr>
    {/each}
  </tbody>
</table>
<p>{t('settings.party.level_note')}</p>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  thead th {
    font-size: var(--t-xs);
    font-weight: 700;
    color: var(--ink-2);
    padding: 0 0 8px;
    width: calc(84px * var(--scale));
  }
  tbody tr {
    border-top: 1px solid var(--line);
  }
  tbody th {
    text-align: left;
    font-weight: 500;
    padding: 10px 16px 10px 0;
  }
  b,
  small {
    display: block;
  }
  b {
    font-weight: 700;
  }
  small,
  p {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  p {
    margin-top: 12px;
    max-width: 60ch;
  }
  tbody td {
    padding: 0;
  }
  label {
    display: grid;
    place-items: center;
    min-height: 52px;
    border-radius: 12px;
    cursor: pointer;
  }
  label:hover {
    background: var(--fill);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: -2px;
  }
  input {
    appearance: none;
    width: 22px;
    height: 22px;
    margin: 0;
    border-radius: 50%;
    border: 2px solid var(--ink-3);
    cursor: pointer;
    outline: 0;
  }
  input:checked {
    border: 7px solid var(--accent);
  }
  @media (max-width: 759px) {
    thead th {
      width: 56px;
    }
    tbody th {
      padding-right: 8px;
    }
  }
</style>
