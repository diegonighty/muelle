<script lang="ts">
  import { detach, bringHome, hide, panelsIn, remember, show } from "../lib/dock.svelte";
  import { t } from "../lib/i18n.svelte";
  import { type Group, type Node, type Split, group, resize } from "../lib/layout";
  import { dragPanel } from "../lib/panel-drag.svelte";
  import type { Area, Panel } from "../lib/panels.svelte";
  import DockNode from "./DockNode.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  /** Smallest size of a part, while there is space for all of them. */
  const MIN_PX = 90;
  const KEY_STEP = 0.03;
  const ICONS: Record<Panel["kind"], IconName> = {
    terminal: "terminal",
    local: "computer",
    remote: "server",
  };

  let { node, area }: { node: Node; area: Area } = $props();
  let parts = $state<HTMLElement>();

  function title(panel: Panel): string {
    const { name } = panel.tab.profile;
    if (panel.kind === "remote") return name;
    const what = t(panel.kind === "terminal" ? "view.terminal" : "files.local");
    // Away from its tab, nothing else says which server it is.
    return panel.tab === area.home ? what : `${what} · ${name}`;
  }

  function setSize(split: Split, index: number, size: number) {
    const box = parts?.getBoundingClientRect();
    if (!area.root || !box) return;
    const both = (split.sizes[index] ?? 0) + (split.sizes[index + 1] ?? 0);
    const least = Math.min(
      MIN_PX / (split.direction === "row" ? box.width : box.height),
      both / 2,
    );
    const valid = Math.min(both - least, Math.max(least, size));
    area.root = resize(area.root, split.id, index, valid);
    remember(area);
  }

  function drag(event: PointerEvent, split: Split, index: number) {
    const handle = event.currentTarget as HTMLElement;
    if (!parts || !handle.hasPointerCapture(event.pointerId)) return;
    const box = parts.getBoundingClientRect();
    const place =
      split.direction === "row"
        ? (event.clientX - box.left) / box.width
        : (event.clientY - box.top) / box.height;
    const before = split.sizes.slice(0, index).reduce((sum, size) => sum + size, 0);
    setSize(split, index, place - before);
  }

  function resizeWithKeys(event: KeyboardEvent, split: Split, index: number) {
    const [shrink, grow] =
      split.direction === "row" ? ["ArrowLeft", "ArrowRight"] : ["ArrowUp", "ArrowDown"];
    if (event.key !== grow && event.key !== shrink) return;
    event.preventDefault();
    const step = event.key === grow ? KEY_STEP : -KEY_STEP;
    setSize(split, index, (split.sizes[index] ?? 0) + step);
  }

  /** Shares the space of two parts equally. */
  function even(split: Split, index: number) {
    setSize(split, index, ((split.sizes[index] ?? 0) + (split.sizes[index + 1] ?? 0)) / 2);
  }

  /** Moves between the panels of a group with the arrow keys. */
  function navigate(event: KeyboardEvent, panels: Panel[], index: number) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    const next = step && panels.at((index + step) % panels.length);
    if (!next) return;
    event.preventDefault();
    show(next);
    const strip = (event.currentTarget as HTMLElement).parentElement;
    strip?.querySelector<HTMLElement>(`[data-panel="${next.id}"]`)?.focus();
  }

  const place = (panel: Panel) => (slot: Element) => panel.place(slot);
</script>

{#if node.type === "split"}
  <div class="split {node.direction}" bind:this={parts}>
    {#each node.children as child, index (child.id)}
      {#if index > 0}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <div
          class="divider"
          role="separator"
          tabindex="0"
          aria-label={t("split.label")}
          aria-orientation={node.direction === "row" ? "vertical" : "horizontal"}
          aria-valuenow={Math.round((node.sizes[index - 1] ?? 0) * 100)}
          onpointerdown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
          onpointermove={(event) => drag(event, node, index - 1)}
          onkeydown={(event) => resizeWithKeys(event, node, index - 1)}
          ondblclick={() => even(node, index - 1)}
        ></div>
      {/if}
      <div class="part" style:flex-grow={node.sizes[index]}>
        <DockNode node={child} {area} />
      </div>
    {/each}
  </div>
{:else}
  {@render cell(node)}
{/if}

{#snippet cell(cell: Group)}
  {const panels = $derived(panelsIn(cell))}
  {const active = $derived(panels.find((panel) => panel.id === cell.active))}
  {const maximized = $derived(area.maximized === cell.id)}
  <section
    class={["cell", { maximized }]}
    data-group={cell.id}
    inert={area.maximized !== null && !maximized}
    style:view-transition-name={`panel-${cell.active.replace(":", "-")}`}
  >
    <header data-strip>
      <div class="tabs" role="tablist" aria-label={t("panel.label")}>
        {#each panels as panel, index (panel.id)}
          <button
            role="tab"
            class={panel.kind}
            data-panel={panel.id}
            aria-selected={panel.id === cell.active}
            tabindex={panel.id === cell.active ? 0 : -1}
            title={t("panel.hint")}
            onpointerdown={(event) => dragPanel(event, panel, title(panel))}
            onclick={() => show(panel)}
            ondblclick={() => area.toggleMaximized(cell)}
            onkeydown={(event) => navigate(event, panels, index)}
          >
            <Icon name={ICONS[panel.kind]} /><span class="ellipsis">{title(panel)}</span>
          </button>
        {/each}
      </div>
      {#if active}
        {#if area.home !== active.tab}
          <button
            class="icon-button"
            aria-label={t("panel.home")}
            title={t("panel.home")}
            onclick={() => bringHome(active)}><Icon name="dock" /></button
          >
        {/if}
        {#if area.home}
          <button
            class="icon-button"
            aria-label={t("panel.detach")}
            title={t("panel.detach")}
            onclick={() => detach(group([active.id]))}><Icon name="detach" /></button
          >
        {/if}
        {#if area.root?.type === "split"}
          {const label = $derived(t(maximized ? "panel.restore" : "window.maximize"))}
          <button
            class="icon-button"
            aria-label={label}
            title={label}
            onclick={() => area.toggleMaximized(cell)}
            ><Icon name={maximized ? "restore" : "maximize"} /></button
          >
        {/if}
        <button
          class="icon-button"
          aria-label={t("panel.hide")}
          title={t("panel.hide")}
          onclick={() => hide(active)}><Icon name="close" /></button
        >
      {/if}
    </header>
    {#each panels as panel (panel.id)}
      <div
        class="slot"
        role="tabpanel"
        aria-label={title(panel)}
        hidden={panel.id !== cell.active}
        {@attach place(panel)}
      ></div>
    {/each}
  </section>
{/snippet}

<style>
  .split {
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  .column {
    flex-direction: column;
  }

  .part {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
  }

  .cell {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }

  .maximized {
    position: absolute;
    z-index: 6;
    inset: 0;
  }

  header {
    display: flex;
    align-items: center;
    gap: 1px;
    height: 30px;
    padding-right: 4px;
    border-bottom: 1px solid var(--line);
  }

  header .icon-button {
    padding: 4px;
  }

  .tabs {
    display: flex;
    flex: 1;
    align-self: stretch;
    min-width: 0;
  }

  .tabs button {
    gap: 7px;
    min-width: 0;
    padding: 0 12px;
    border-radius: 0;
    color: var(--muted);
    font-size: 12.5px;
    font-weight: 600;
    touch-action: none;
  }

  .tabs button[aria-selected="true"] {
    color: var(--accent);
  }

  /* Only needed to tell which one of several is visible. */
  .tabs button[aria-selected="true"]:not(:only-child) {
    box-shadow: inset 0 -2px var(--accent);
  }

  .terminal {
    --accent: var(--text);
  }

  .local {
    --accent: var(--local);
  }

  .remote {
    --accent: var(--remote);
  }

  .slot {
    flex: 1;
    min-height: 0;
  }

  .slot > :global(.panel-host) {
    height: 100%;
  }

  .divider {
    display: grid;
    flex: 0 0 7px;
    place-items: center;
    border-inline: 1px solid var(--line);
    cursor: ew-resize;
    touch-action: none;
  }

  .column > .divider {
    border-block: 1px solid var(--line);
    border-inline: 0;
    cursor: ns-resize;
  }

  .divider::after {
    width: 2px;
    height: 36px;
    border-radius: 2px;
    background: var(--line-strong);
    transition:
      background-color var(--quick),
      transform 200ms var(--ease);
    content: "";
  }

  .column > .divider::after {
    width: 36px;
    height: 2px;
  }

  .divider:hover::after,
  .divider:active::after {
    transform: scale(1.35);
    background: var(--remote);
  }
</style>
