<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { SessionTab, type Tab, app } from "../lib/state.svelte";
  import { flip } from "svelte/animate";
  import { cubicOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
  import { ms } from "../lib/motion";
  import { dragTab } from "../lib/panel-drag.svelte";
  import { views } from "../lib/views.svelte";
  import Icon from "./Icon.svelte";
  import LayoutMenu from "./LayoutMenu.svelte";
  import WindowControls from "./WindowControls.svelte";

  function title(tab: Tab): string {
    if (tab instanceof SessionTab) return tab.profile.name;
    if (tab.kind === "settings") return t("settings.title");
    return tab.profile ? t("form.editTitle") : t("form.newTitle");
  }
</script>

<header data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>{t("app.name")}</div>

  <nav aria-label={t("tabs.label")} data-tabs data-tauri-drag-region>
    {#each app.tabs as tab (tab.id)}
      <div
        class={["tab", { active: tab === app.active }]}
        data-tab={tab.id}
        in:fly={{ y: 10, duration: ms(200), easing: cubicOut }}
        out:fade={{ duration: ms(90) }}
        animate:flip={{ duration: ms(200), easing: cubicOut }}
      >
        <button
          class="name"
          aria-current={tab === app.active ? "page" : undefined}
          onpointerdown={(event) => dragTab(event, tab, title(tab))}
          onclick={() => (app.activeId = tab.id)}
          onauxclick={(event) => event.button === 1 && app.close(tab)}
        >
          {#if tab instanceof SessionTab}<span class="dot {tab.status}"></span>{/if}
          <span class="ellipsis">{title(tab)}</span>
        </button>
        <button
          class="icon-button"
          aria-label={t("tabs.close", { name: title(tab) })}
          onclick={() => app.close(tab)}
        >
          <Icon name="close" />
        </button>
      </div>
    {/each}
    <button
      class="icon-button"
      aria-label={t("tabs.new")}
      title={t("tabs.new")}
      onclick={() => app.openForm(null)}
    >
      <Icon name="plus" />
    </button>
  </nav>

  {#if app.active instanceof SessionTab}
    <LayoutMenu tab={app.active} />
  {/if}

  <WindowControls view={views.main} />
</header>

<style>
  header {
    display: flex;
    grid-column: 1 / 3;
    align-items: center;
    gap: 6px;
    border-bottom: 1px solid var(--line);
  }

  .brand {
    width: 218px;
    padding-left: 16px;
    font-size: 14px;
    font-weight: 600;
  }

  nav {
    display: flex;
    flex: 1;
    align-items: center;
    align-self: stretch;
    gap: 2px;
    min-width: 0;
  }

  .tab {
    display: flex;
    align-items: center;
    align-self: flex-end;
    height: 36px;
    min-width: 0;
    max-width: 220px;
    padding-right: 4px;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: 8px 8px 0 0;
    color: var(--muted);
    transition:
      background-color var(--quick),
      border-color var(--quick),
      color var(--quick);
  }

  .tab.active {
    border-color: var(--line);
    background: var(--raised);
    color: var(--text);
  }

  .name {
    gap: 8px;
    min-width: 0;
    padding-left: 12px;
  }

  .name:hover:not(:disabled) {
    background: none;
    color: var(--text);
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border: 1.5px solid var(--muted);
    border-radius: 50%;
    transition:
      background-color 240ms,
      border-color 240ms;
  }

  .dot.connecting {
    animation: pulse 1.1s ease-in-out infinite;
  }

  .dot.ready {
    border-color: var(--success);
    background: var(--success);
  }

  .dot.failed {
    border-color: var(--danger);
  }
</style>
