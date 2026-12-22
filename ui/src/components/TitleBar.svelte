<script lang="ts">
  import type { Settings } from "../lib/api";
  import { type Key, t } from "../lib/i18n.svelte";
  import { SessionTab, type Tab, app } from "../lib/state.svelte";
  import { flip } from "svelte/animate";
  import { cubicOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
  import { morph, ms, slidingPill } from "../lib/motion";
  import Icon, { type IconName } from "./Icon.svelte";
  import WindowControls from "./WindowControls.svelte";

  const views: { value: Settings["appearance"]["view"]; icon: IconName; label: Key }[] = [
    { value: "terminal", icon: "terminal", label: "view.terminal" },
    { value: "both", icon: "stacked", label: "view.both" },
    { value: "files", icon: "folder", label: "view.files" },
  ];
  const appearance = $derived(app.settings.appearance);
  const otherLayout = $derived(appearance.layout === "stacked" ? "side" : "stacked");

  function title(tab: Tab): string {
    if (tab instanceof SessionTab) return tab.profile.name;
    if (tab.kind === "settings") return t("settings.title");
    return tab.profile ? t("form.editTitle") : t("form.newTitle");
  }

  function setView(view: Settings["appearance"]["view"]) {
    morph(() => (app.settings.appearance.view = view));
    app.saveSettingsSoon();
  }

  function toggleLayout() {
    const layout = otherLayout;
    morph(() => (app.settings.appearance.layout = layout));
    app.saveSettingsSoon();
  }
</script>

<header data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>{t("app.name")}</div>

  <nav aria-label={t("tabs.label")} data-tauri-drag-region>
    {#each app.tabs as tab (tab.id)}
      <div
        class={["tab", { active: tab === app.active }]}
        in:fly={{ y: 10, duration: ms(200), easing: cubicOut }}
        out:fade={{ duration: ms(90) }}
        animate:flip={{ duration: ms(200), easing: cubicOut }}
      >
        <button
          class="name"
          aria-current={tab === app.active ? "page" : undefined}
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
    {#if appearance.view === "both"}
      <button
        class="icon-button"
        aria-label={t(`layout.${otherLayout}`)}
        title={t(`layout.${otherLayout}`)}
        onclick={toggleLayout}
      >
        <Icon name={otherLayout} />
      </button>
    {/if}
    <div class="segmented" role="group" aria-label={t("view.label")} {@attach slidingPill}>
      {#each views as { value, icon, label } (value)}
        <button aria-pressed={appearance.view === value} onclick={() => setView(value)}>
          <Icon name={icon} />{t(label)}
        </button>
      {/each}
    </div>
  {/if}

  <WindowControls />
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
