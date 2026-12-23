<script lang="ts">
  import { dissolve, panelsIn, systemWindow } from "../lib/dock.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { Area } from "../lib/panels.svelte";
  import { app } from "../lib/state.svelte";
  import type { View } from "../lib/views.svelte";
  import AreaView from "./AreaView.svelte";
  import Icon from "./Icon.svelte";
  import Overlays from "./Overlays.svelte";
  import WindowControls from "./WindowControls.svelte";

  let { view, area }: { view: View; area: Area } = $props();
  const frame = $derived(systemWindow(view));
  const names = $derived(
    [...new Set(panelsIn(area.root).map((panel) => panel.tab.profile.name))].join(", "),
  );

  $effect(() => {
    view.window.document.title = names ? `${names} - ${t("app.name")}` : t("app.name");
  });

  $effect(() => {
    view.window.document.documentElement.dataset.theme = app.settings.appearance.theme;
  });

  // The page has no permissions of its own, so the usual attribute does nothing.
  function grab(event: PointerEvent) {
    if (event.button === 0 && event.target === event.currentTarget) void frame.startDragging();
  }
</script>

<div class="window">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header
    onpointerdown={grab}
    ondblclick={(event) => event.target === event.currentTarget && frame.toggleMaximize()}
  >
    <h1 class="ellipsis">{names}</h1>
    <button onclick={() => dissolve(view)}><Icon name="dock" />{t("panel.homeAll")}</button>
    <WindowControls {view} />
  </header>
  <AreaView {area} {view} />
</div>
<Overlays {view} />

<style>
  .window {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
  }

  header {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    border-bottom: 1px solid var(--line);
  }

  h1 {
    flex: 1;
    min-width: 0;
    padding-left: 14px;
    font-size: 13px;
    font-weight: 600;
    pointer-events: none;
  }
</style>
