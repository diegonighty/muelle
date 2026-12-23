<script lang="ts">
  import type { Panel } from "../lib/panels.svelte";
  import FilePane from "./FilePane.svelte";
  import TerminalPane from "./TerminalPane.svelte";

  let { panel }: { panel: Panel } = $props();
</script>

{#if panel.kind === "terminal"}
  <TerminalPane {panel} />
{:else}
  <FilePane {panel} side={panel.kind} />
{/if}
