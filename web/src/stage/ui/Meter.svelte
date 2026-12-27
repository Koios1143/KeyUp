<script lang="ts">
  let {
    db,
    color = 'var(--ink)',
    label,
  }: { db: number | undefined; color?: string; label: string } = $props();
  const v = $derived(db === undefined ? 0 : Math.min(1, Math.max(0, (db + 55) / 50)));
</script>

<span
  role="meter"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={Math.round(v * 100)}
  style:--v={v}
  style:--c={v > 0.96 ? 'var(--bad)' : color}
></span>

<style>
  span {
    display: block;
    height: 6px;
    border-radius: 3px;
    background: var(--fill-2);
    overflow: hidden;
  }
  span::after {
    content: '';
    display: block;
    height: 100%;
    background: var(--c);
    transform: scaleX(var(--v));
    transform-origin: 0;
    transition: transform 70ms linear;
  }
</style>
