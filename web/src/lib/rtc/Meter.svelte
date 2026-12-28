<script lang="ts">
  /** Level meter. 0 to 1; above 0.92 counts as too loud. */
  let { level, label }: { level: number; label: string } = $props();
</script>

<div
  role="meter"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(level * 100)}
>
  <i class={{ hot: level > 0.92 }} style:transform="scaleX({level})"></i>
</div>

<style>
  div {
    height: 8px;
    border-radius: 4px;
    background: var(--fill-2);
    overflow: hidden;
  }
  i {
    display: block;
    height: 100%;
    background: var(--good);
    transform-origin: 0;
    transition: transform 0.09s linear;
  }
  .hot {
    background: var(--bad);
  }
</style>
