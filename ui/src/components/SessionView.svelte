<script lang="ts">
  import { describe } from "../lib/errors";
  import { t } from "../lib/i18n.svelte";
  import { type SessionTab, app, selectedSources, transfer } from "../lib/state.svelte";
  import FilePane from "./FilePane.svelte";
  import Icon from "./Icon.svelte";
  import TerminalPane from "./TerminalPane.svelte";

  const MIN_RATIO = 0.15;
  const MAX_RATIO = 0.85;
  const KEY_STEP = 0.03;

  let { tab, visible }: { tab: SessionTab; visible: boolean } = $props();
  let area = $state<HTMLElement>();
  const appearance = $derived(app.settings.appearance);
  const stacked = $derived(appearance.layout === "stacked");
  const uploads = $derived(selectedSources(tab.local));
  const downloads = $derived(selectedSources(tab.remote));

  // The terminal comes first when stacked and last when side by side.
  const tracks = $derived(
    stacked
      ? `minmax(0, ${appearance.splitRatio}fr) 7px minmax(0, ${1 - appearance.splitRatio}fr)`
      : `minmax(0, ${1 - appearance.splitRatio}fr) 7px minmax(0, ${appearance.splitRatio}fr)`,
  );

  function setRatio(ratio: number) {
    app.settings.appearance.splitRatio = Math.min(MAX_RATIO, Math.max(MIN_RATIO, ratio));
    app.saveSettingsSoon();
  }

  function resize(event: PointerEvent) {
    const handle = event.currentTarget as HTMLElement;
    if (!area || !handle.hasPointerCapture(event.pointerId)) return;
    const box = area.getBoundingClientRect();
    setRatio(
      stacked
        ? (event.clientY - box.top) / box.height
        : 1 - (event.clientX - box.left) / box.width,
    );
  }

  function resizeWithKeys(event: KeyboardEvent) {
    const grow = stacked ? "ArrowDown" : "ArrowLeft";
    const shrink = stacked ? "ArrowUp" : "ArrowRight";
    if (event.key !== grow && event.key !== shrink) return;
    event.preventDefault();
    setRatio(appearance.splitRatio + (event.key === grow ? KEY_STEP : -KEY_STEP));
  }
</script>

<section class="enter" hidden={!visible}>
  {#if tab.status !== "ready"}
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
        <button class="button" onclick={() => app.openForm(tab.profile)}>
          {t("session.edit")}
        </button>
        <button class="button primary" onclick={() => tab.connect()}>
          {t("session.reconnect")}
        </button>
      {/if}
    </div>
  {/if}

  <div
    class="area {appearance.view} {appearance.layout}"
    bind:this={area}
    style:--tracks={tracks}
  >
    <div class="terminal" hidden={appearance.view === "files"}>
      <TerminalPane {tab} visible={visible && appearance.view !== "files"} />
    </div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="divider"
      hidden={appearance.view !== "both"}
      role="separator"
      tabindex="0"
      aria-label={t("split.label")}
      aria-orientation={stacked ? "horizontal" : "vertical"}
      aria-valuenow={Math.round(appearance.splitRatio * 100)}
      onpointerdown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
      onpointermove={resize}
      onkeydown={resizeWithKeys}
    ></div>
    <div class="files" hidden={appearance.view === "terminal"}>
      <FilePane {tab} side="local" />
      <div class="transfer">
        <button
          class="upload"
          disabled={!tab.session || uploads.length === 0}
          aria-label={t("files.uploadSelection", { path: tab.remote.path })}
          title={t("files.uploadSelection", { path: tab.remote.path })}
          onclick={() => transfer(tab, "upload", uploads)}
        >
          <Icon name="right" />
        </button>
        <button
          class="download"
          disabled={!tab.session || downloads.length === 0}
          aria-label={t("files.downloadSelection", { path: tab.local.path })}
          title={t("files.downloadSelection", { path: tab.local.path })}
          onclick={() => transfer(tab, "download", downloads)}
        >
          <Icon name="left" />
        </button>
      </div>
      <FilePane {tab} side="remote" />
    </div>
  </div>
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

  .area {
    display: grid;
    flex: 1;
    min-height: 0;
  }

  .area > div {
    min-width: 0;
    min-height: 0;
  }

  /* Names for the movement of the panes. Hidden sessions do not take part. */
  .area > .terminal {
    view-transition-name: terminal;
  }

  .area > .files {
    view-transition-name: files;
  }

  .area > .divider {
    view-transition-name: divider;
  }

  .area.both.stacked {
    grid-template-rows: var(--tracks);
  }

  .area.both.side {
    grid-template-columns: var(--tracks);
  }

  .area.both.side .terminal {
    grid-area: 1 / 3;
  }

  .area.both.side .divider {
    grid-area: 1 / 2;
  }

  .area.both.side .files {
    grid-area: 1 / 1;
  }

  .divider {
    display: grid;
    place-items: center;
    border-block: 1px solid var(--line);
    cursor: ns-resize;
    touch-action: none;
  }

  .side .divider {
    border-block: 0;
    border-inline: 1px solid var(--line);
    cursor: ew-resize;
  }

  .divider::after {
    width: 36px;
    height: 2px;
    border-radius: 2px;
    background: var(--line-strong);
    transition:
      background-color var(--quick),
      transform 200ms var(--ease);
    content: "";
  }

  .side .divider::after {
    width: 2px;
    height: 36px;
  }

  .divider:hover::after,
  .divider:active::after {
    transform: scale(1.35);
    background: var(--remote);
  }

  .files {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 40px minmax(0, 1fr);
  }

  .transfer {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    border-inline: 1px solid var(--line);
  }

  .transfer button {
    width: 30px;
    height: 38px;
    padding: 0;
    background: var(--raised);
  }

  .upload:not(:disabled) {
    background: var(--remote);
    color: var(--on-accent);
  }

  .download:not(:disabled) {
    background: var(--local);
    color: var(--on-accent);
  }

  .transfer button:hover:not(:disabled) {
    background: var(--text);
    color: var(--ground);
  }
</style>
