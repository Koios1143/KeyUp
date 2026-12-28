<!-- Red recording dot, sized with the text next to it. -->
<script lang="ts">
  import { t } from '@/lib/i18n';
</script>

<i role="img" aria-label={t('queue.record.now')} title={t('queue.record.now')}></i>

<style>
  i {
    display: inline-block;
    flex: none;
    width: 0.56em;
    height: 0.56em;
    border-radius: 50%;
    background: #ff4b3e;
    box-shadow: 0 0 0 0.1em rgb(0 0 0 / 0.35);
    vertical-align: 0.08em;
    animation: beat 2s ease-in-out infinite;
  }
  @keyframes beat {
    50% {
      opacity: 0.45;
    }
  }
  :global(.calm-motion) i {
    animation: none;
  }
  @media (prefers-reduced-motion: reduce) {
    i {
      animation: none;
    }
  }
</style>
