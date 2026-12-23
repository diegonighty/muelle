<script lang="ts">
  import { panelsIn } from "../lib/dock.svelte";
  import { describe } from "../lib/errors";
  import { t } from "../lib/i18n.svelte";
  import type { Area } from "../lib/panels.svelte";
  import { app } from "../lib/state.svelte";
  import type { View } from "../lib/views.svelte";
  import DockNode from "./DockNode.svelte";
  import DropPreview from "./DropPreview.svelte";
  import Icon from "./Icon.svelte";

  let { area, view, visible = true }: { area: Area; view: View; visible?: boolean } = $props();

  /** Sessions with something here that need attention. */
  const troubled = $derived(
    [...new Set([...(area.home ? [area.home] : []), ...panelsIn(area.root).map((each) => each.tab)])].filter(
      (tab) => tab.status !== "ready",
    ),
  );
</script>

<section class="enter" hidden={!visible}>
  {#each troubled as tab (tab.id)}
    <div class={["notice", { problem: tab.status !== "connecting" }]} role="status">
      {#if tab.status === "connecting"}
        {t("session.connecting", { name: tab.profile.name })}
      {:else}
        <Icon name="warning" />
        <span class="grow">
          {t(tab.status === "failed" ? "session.failed" : "session.closed", {
            name: tab.profile.name,
          })}
          {#if tab.error}{describe(tab.error)}{/if}
        </span>
        {#if area.home}
          <button class="button" onclick={() => app.openForm(tab.profile)}>
            {t("session.edit")}
          </button>
        {/if}
        <button class="button primary" onclick={() => tab.connect()}>
          {t("session.reconnect")}
        </button>
      {/if}
    </div>
  {/each}

  <div class="dock" data-area={area.id}>
    {#if area.root}
      <DockNode node={area.root} {area} />
    {:else}
      <p class="muted">{t("panel.none")}</p>
    {/if}
  </div>
  {#if visible}<DropPreview {area} {view} />{/if}
</section>

<style>
  section {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }

  .notice.problem {
    background: var(--danger-tint);
    color: var(--text);
  }

  .notice.problem :global(svg) {
    color: var(--danger);
  }

  .dock {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
  }

  p {
    margin: auto;
    padding: 24px;
    text-align: center;
  }
</style>
