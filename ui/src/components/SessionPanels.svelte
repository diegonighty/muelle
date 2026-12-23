<script lang="ts">
  import { mount, onMount, unmount } from "svelte";
  import { PANEL_KINDS } from "../lib/panels.svelte";
  import type { SessionTab } from "../lib/state.svelte";
  import PanelView from "./PanelView.svelte";

  let { tab }: { tab: SessionTab } = $props();

  // Each panel is drawn apart, so that its events work in any window.
  onMount(() => {
    const panels = PANEL_KINDS.map((kind) => tab.panels[kind]);
    const drawn = panels.map((panel) =>
      mount(PanelView, { target: panel.host, props: { panel } }),
    );
    return () => {
      for (const view of drawn) void unmount(view);
      for (const panel of panels) panel.host.remove();
    };
  });
</script>
