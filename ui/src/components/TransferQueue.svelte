<script lang="ts">
  import { type Transfer, api } from "../lib/api";
  import { reportError } from "../lib/dialogs.svelte";
  import { describe } from "../lib/errors";
  import { formatBytes, formatDuration } from "../lib/format";
  import { language, t, tn } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
  import { ms } from "../lib/motion";
  import Icon, { type IconName } from "./Icon.svelte";

  const isActive = ({ state }: Transfer) => state === "running" || state === "queued";
  const newestFirst = $derived([...app.transfers.values()].reverse());
  const items = $derived([
    ...newestFirst.filter((item) => item.state === "running"),
    ...newestFirst.filter((item) => item.state !== "running"),
  ]);
  const active = $derived(items.filter(isActive).length);
  const finished = $derived(items.some((item) => item.state === "completed"));

  function icon(item: Transfer): IconName {
    if (item.state === "completed") return "check";
    if (item.state === "failed") return "warning";
    return item.direction === "upload" ? "right" : "left";
  }

  function percentage({ state, bytesDone, bytesTotal }: Transfer): number {
    if (state === "completed") return 100;
    return bytesTotal > 0 ? Math.min(100, (bytesDone / bytesTotal) * 100) : 0;
  }

  function status(item: Transfer): string {
    if (item.error) return describe(item.error);
    if (item.state === "completed" && item.skipped > 0) {
      return tn("transfers.skipped", item.skipped);
    }
    if (item.state !== "running" || item.bytesPerSecond <= 0) {
      return t(`transfers.state.${item.state}`);
    }
    const speed = `${formatBytes(item.bytesPerSecond, language())}/s`;
    const left = (item.bytesTotal - item.bytesDone) / item.bytesPerSecond;
    return `${speed}, ${formatDuration(left)}`;
  }

  const sessionFor = (item: Transfer) => app.tabOf(item.session)?.session ?? null;

  function resume(item: Transfer, overwrite = false) {
    const session = sessionFor(item);
    if (session) api.resumeTransfer(item.id, session, overwrite).catch(reportError);
  }

  async function clear() {
    try {
      await api.clearFinishedTransfers();
      for (const item of items) if (item.state === "completed") app.transfers.delete(item.id);
    } catch (error) {
      reportError(error);
    }
  }
</script>

<section aria-label={t("transfers.title")}>
  <header>
    <h2>{t("transfers.title")}</h2>
    <span class="muted">{active > 0 ? tn("transfers.active", active) : ""}</span>
    <span class="grow"></span>
    {#if finished}<button class="muted" onclick={clear}>{t("transfers.clear")}</button>{/if}
  </header>
  <ul>
    {#each items as item (item.id)}
      {const label = $derived(status(item))}
      <li
        class="{item.direction} {item.state}"
        in:fly={{ y: -10, duration: ms(220), easing: cubicOut }}
        out:fade={{ duration: ms(120) }}
      >
        <Icon name={icon(item)} />
        <span class="ellipsis" title={item.source}>
          {item.name}
          {#if item.filesTotal > 1}
            <span class="muted">
              {t("transfers.files", { done: item.filesDone, total: item.filesTotal })}
            </span>
          {/if}
        </span>
        <span class="destination ellipsis" title={item.destination}>{item.destination}</span>
        <progress
          max="100"
          value={percentage(item)}
          aria-label={t("transfers.progress", { name: item.name })}
        ></progress>
        <span class="status ellipsis" title={label}>{label}</span>
        <span class="actions">
          {#if item.error?.code === "alreadyExists"}
            <button disabled={!sessionFor(item)} onclick={() => resume(item, true)}>
              {t("transfers.replace")}
            </button>
          {:else if item.state === "paused" || item.state === "failed"}
            <button
              class="icon-button"
              disabled={!sessionFor(item)}
              aria-label={t("transfers.resume", { name: item.name })}
              title={t("transfers.resume", { name: item.name })}
              onclick={() => resume(item)}><Icon name="play" /></button
            >
          {:else if isActive(item)}
            <button
              class="icon-button"
              aria-label={t("transfers.pause", { name: item.name })}
              title={t("transfers.pause", { name: item.name })}
              onclick={() => api.pauseTransfer(item.id).catch(reportError)}
              ><Icon name="pause" /></button
            >
          {/if}
          {#if item.state !== "completed"}
            <button
              class="icon-button"
              aria-label={t("transfers.cancel", { name: item.name })}
              title={t("transfers.cancel", { name: item.name })}
              onclick={() => api.cancelTransfer(item.id).catch(reportError)}
              ><Icon name="close" /></button
            >
          {/if}
        </span>
      </li>
    {:else}
      <li class="empty muted">{t("transfers.empty")}</li>
    {/each}
  </ul>
</section>

<style>
  section {
    display: flex;
    flex: none;
    flex-direction: column;
    height: 124px;
    border-top: 1px solid var(--line);
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    padding: 0 8px 0 12px;
  }

  h2 {
    font-size: 13px;
    font-weight: 600;
  }

  ul {
    flex: 1;
    overflow-y: auto;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: 16px minmax(80px, 1.2fr) minmax(0, 1fr) minmax(60px, 1fr) minmax(90px, 1fr) auto;
    align-items: center;
    gap: 10px;
    height: 29px;
    padding: 0 8px 0 12px;
    font-variant-numeric: tabular-nums;
  }

  li.empty {
    display: block;
    padding-top: 4px;
  }

  /* The color always tells where the files are going. */
  .upload {
    --accent: var(--remote);
  }

  .download {
    --accent: var(--local);
  }

  .completed {
    --accent: var(--success);
  }

  .failed {
    --accent: var(--danger);
  }

  li > :global(svg) {
    color: var(--accent);
    transition: color 240ms;
  }

  .destination {
    color: var(--muted);
    font: 12px var(--font-mono);
  }

  .status {
    color: var(--muted);
  }

  .failed .status {
    color: var(--danger);
  }

  progress {
    width: 100%;
    height: 6px;
    overflow: hidden;
    border: 0;
    border-radius: 3px;
    appearance: none;
    background: var(--raised);
  }

  progress::-webkit-progress-bar {
    background: var(--raised);
  }

  progress::-webkit-progress-value {
    background: var(--accent);
    /* As long as the time between updates, so that it never stops. */
    transition:
      inline-size 240ms linear,
      background-color 240ms;
  }

  .paused progress {
    opacity: 0.5;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    min-width: 54px;
  }
</style>
