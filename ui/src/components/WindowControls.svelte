<script lang="ts">
  import { systemWindow } from "../lib/dock.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { View } from "../lib/views.svelte";
  import Icon from "./Icon.svelte";

  let { view }: { view: View } = $props();
  const appWindow = $derived(systemWindow(view));
</script>

<div class="controls">
  <button aria-label={t("window.minimize")} onclick={() => appWindow.minimize()}>
    <Icon name="minimize" />
  </button>
  <button aria-label={t("window.maximize")} onclick={() => appWindow.toggleMaximize()}>
    <Icon name="maximize" />
  </button>
  <button class="close" aria-label={t("window.close")} onclick={() => appWindow.close()}>
    <Icon name="close" />
  </button>
</div>

<style>
  .controls {
    display: flex;
    align-self: stretch;
  }

  .controls button {
    width: 44px;
    border-radius: 0;
    color: var(--muted);
  }

  .controls .close:hover {
    background: #c42b1c;
    color: #ffffff;
  }
</style>
