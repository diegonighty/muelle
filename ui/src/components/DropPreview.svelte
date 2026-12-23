<script lang="ts">
  import { fade } from "svelte/transition";
  import { ms } from "../lib/motion";
  import { panelDrag } from "../lib/panel-drag.svelte";
  import type { Area } from "../lib/panels.svelte";
  import type { View } from "../lib/views.svelte";

  let { area, view }: { area: Area; view: View } = $props();
  const landing = $derived(
    panelDrag.current?.view === view && panelDrag.current.landing?.area === area
      ? panelDrag.current.landing
      : null,
  );
</script>

{#if landing}
  <div
    aria-hidden="true"
    style:left="{landing.box.left}px"
    style:top="{landing.box.top}px"
    style:width="{landing.box.width}px"
    style:height="{landing.box.height}px"
    transition:fade={{ duration: ms(100) }}
  ></div>
{/if}

<style>
  div {
    position: fixed;
    z-index: 8;
    border: 2px solid var(--remote);
    border-radius: 8px;
    background: color-mix(in srgb, var(--remote) 18%, transparent);
    pointer-events: none;
  }
</style>
