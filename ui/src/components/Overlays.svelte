<script lang="ts">
  import type { View } from "../lib/views.svelte";
  import DialogHost from "./DialogHost.svelte";
  import DragImage from "./DragImage.svelte";
  import PanelDragImage from "./PanelDragImage.svelte";

  let { view }: { view: View } = $props();

  // The webview's own menu offers actions, such as reloading, that would lose
  // every session. Text fields and the terminal keep it for copy and paste.
  function hideBrowserMenu(event: MouseEvent) {
    const target = event.target as Element;
    if (!target.closest("input, .xterm")) event.preventDefault();
  }

  $effect(() => {
    const page = view.window;
    page.addEventListener("contextmenu", hideBrowserMenu);
    return () => page.removeEventListener("contextmenu", hideBrowserMenu);
  });
</script>

<DragImage {view} />
<PanelDragImage {view} />
<DialogHost {view} />
