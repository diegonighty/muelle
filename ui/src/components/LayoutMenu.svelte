<script lang="ts">
  import {
    arrange,
    areaOf,
    bringHome,
    detach,
    gather,
    gridOfTerminals,
    hide,
    isScattered,
  } from "../lib/dock.svelte";
  import { t } from "../lib/i18n.svelte";
  import { PANEL_KINDS, PRESETS, type Panel, type Preset } from "../lib/panels.svelte";
  import { type SessionTab, app } from "../lib/state.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  const ICONS: Record<Preset, IconName> = {
    stacked: "stacked",
    side: "side",
    columns: "columns",
    terminal: "terminal",
    files: "folder",
  };

  let { tab }: { tab: SessionTab } = $props();
  let element = $state<HTMLElement>();

  function name(panel: Panel): string {
    if (panel.kind === "remote") return tab.profile.name;
    return t(panel.kind === "terminal" ? "view.terminal" : "files.local");
  }

  function run(action: () => void) {
    element?.hidePopover();
    action();
  }
</script>

<button class="open" popovertarget="layout-menu">
  <Icon name="stacked" />{t("layout.label")}
</button>

<div class="menu" id="layout-menu" popover bind:this={element}>
  <div class="presets" role="group" aria-label={t("layout.label")}>
    {#each PRESETS as preset (preset)}
      <button
        aria-label={t(`layout.${preset}`)}
        title={t(`layout.${preset}`)}
        onclick={() => run(() => arrange(tab, preset))}><Icon name={ICONS[preset]} /></button
      >
    {/each}
  </div>

  <h2 class="muted">{t("view.label")}</h2>
  {#each PANEL_KINDS as kind (kind)}
    {const panel = $derived(tab.panels[kind])}
    {const shown = $derived(areaOf(panel) !== undefined)}
    <label>
      <input
        type="checkbox"
        checked={shown}
        onchange={() => (shown ? hide(panel) : bringHome(panel))}
      />{name(panel)}
    </label>
  {/each}

  <hr />
  <button
    disabled={app.sessions.length < 2}
    onclick={() => run(() => gridOfTerminals(tab))}><Icon name="grid" />{t("layout.grid")}</button
  >
  <button
    disabled={!tab.area.root}
    onclick={() => run(() => tab.area.root && detach(tab.area.root))}
    ><Icon name="detach" />{t("layout.detach")}</button
  >
  <button disabled={!isScattered(tab)} onclick={() => run(() => gather(tab))}
    ><Icon name="dock" />{t("layout.gather")}</button
  >
</div>

<style>
  .open {
    anchor-name: --layout;
    color: var(--muted);
  }

  .menu {
    position-anchor: --layout;
    inset: auto;
    top: calc(anchor(bottom) + 6px);
    right: anchor(right);
    width: max-content;
    min-width: 230px;
    padding: 8px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--field);
    color: var(--text);
    box-shadow: var(--shadow);
  }

  .menu:popover-open {
    display: grid;
    animation: pop 140ms var(--ease);
  }

  .presets {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 4px;
  }

  .presets button {
    justify-content: center;
    padding: 9px;
    background: var(--raised);
  }

  .presets button:hover {
    background: var(--line);
  }

  .presets :global(svg) {
    width: 22px;
    height: 22px;
    stroke-width: 1.1;
  }

  h2 {
    padding: 10px 8px 2px;
    font-size: 12px;
    font-weight: 600;
  }

  label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
  }

  hr {
    width: 100%;
    margin: 6px 0;
    border: 0;
    border-top: 1px solid var(--line);
  }

  .menu > button {
    justify-content: flex-start;
    gap: 8px;
    padding: 7px 8px;
  }
</style>
