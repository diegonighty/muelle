<script lang="ts">
  import { drag } from "../lib/drag.svelte";
  import { tn } from "../lib/i18n.svelte";
</script>

{#if drag.current && !drag.current.external}
  {const { x, y, from, sources } = $derived(drag.current)}
  <div class={from} style:transform="translate({x + 14}px, {y + 10}px)">
    {sources.length === 1 ? sources[0]?.name : tn("drop.items", sources.length)}
  </div>
{/if}

<style>
  div {
    position: fixed;
    z-index: 10;
    top: 0;
    left: 0;
    max-width: 260px;
    overflow: hidden;
    padding: 6px 12px;
    border-radius: var(--radius);
    color: var(--on-accent);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  .local {
    background: var(--local);
  }

  .remote {
    background: var(--remote);
  }
</style>
