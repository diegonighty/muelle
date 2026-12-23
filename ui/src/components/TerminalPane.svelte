<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { SearchAddon } from "@xterm/addon-search";
  import { WebglAddon } from "@xterm/addon-webgl";
  import { Terminal } from "@xterm/xterm";
  import { tick, untrack } from "svelte";
  import { type TerminalMessage, api } from "../lib/api";
  import { reportError } from "../lib/dialogs.svelte";
  import { t } from "../lib/i18n.svelte";
  import { parseWorkingDirectory } from "../lib/paths";
  import { isShown } from "../lib/dock.svelte";
  import type { Panel } from "../lib/panels.svelte";
  import { app } from "../lib/state.svelte";
  import { terminalTheme } from "../lib/themes";
  import Icon from "./Icon.svelte";

  const OSC_WORKING_DIRECTORY = 7;
  /** Acknowledge drawn output in batches of this share of the flow window. */
  const ACKNOWLEDGE_SHARE = 1 / 8;

  let { panel }: { panel: Panel } = $props();
  const tab = $derived(panel.tab);
  const visible = $derived(isShown(panel));
  /** Among the terminals of other servers in a tab, its own gets the keyboard. */
  const eager = $derived(visible && (tab === app.active || panel.window !== window));
  let host = $state<HTMLElement>();
  let searchInput = $state<HTMLInputElement>();
  let searching = $state(false);
  let query = $state("");
  let terminal: Terminal | undefined;
  const fit = new FitAddon();
  const search = new SearchAddon();

  $effect(() => {
    if (!host) return;
    return untrack(() => create(host!));
  });

  function create(element: HTMLElement) {
    const settings = app.settings.terminal;
    const created = new Terminal({
      allowProposedApi: false,
      cursorBlink: settings.cursorBlink,
      fontFamily: settings.fontFamily,
      fontSize: settings.fontSize,
      lineHeight: settings.lineHeight,
      scrollback: settings.scrollback,
      theme: terminalTheme(),
    });
    created.loadAddon(fit);
    created.loadAddon(search);
    created.open(element);
    try {
      const webgl = new WebglAddon();
      // Without a graphics context the terminal falls back to plain drawing.
      webgl.onContextLoss(() => webgl.dispose());
      created.loadAddon(webgl);
    } catch (error) {
      console.warn("WebGL is not available", error);
    }
    created.attachCustomKeyEventHandler(handleShortcut);
    created.onData((data) => {
      if (tab.session) api.writeTerminal(tab.session, data).catch(() => {});
    });
    created.onResize(({ cols, rows }) => {
      if (tab.session) api.resizeTerminal(tab.session, cols, rows).catch(() => {});
    });
    created.parser.registerOscHandler(OSC_WORKING_DIRECTORY, (report) => {
      tab.shellDirectory = parseWorkingDirectory(report) ?? tab.shellDirectory;
      return true;
    });
    terminal = created;
    return () => created.dispose();
  }

  // After moving to another window, the terminal has to draw with that one.
  $effect(() => {
    const page = panel.window as Window & typeof globalThis;
    if (!host) return;
    const element = host;
    untrack(() => terminal?.open(element));
    const observer = new page.ResizeObserver(() => {
      if (element.offsetParent) fit.fit();
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  // Start a shell for each new session, keeping the text of the previous one.
  $effect(() => {
    const { session } = tab;
    if (session && terminal) untrack(() => void openShell(session, terminal!));
  });

  async function openShell(session: string, target: Terminal) {
    if (host?.offsetParent) fit.fit();
    const batch = app.settings.terminal.flowControlBytes * ACKNOWLEDGE_SHARE;
    let drawn = 0;
    const receive = (message: TerminalMessage) => {
      if (tab.session !== session) return;
      if (!(message instanceof ArrayBuffer)) return tab.closed();
      target.write(new Uint8Array(message), () => {
        drawn += message.byteLength;
        if (drawn < batch) return;
        api.acknowledgeTerminal(session, drawn).catch(() => {});
        drawn = 0;
      });
    };
    try {
      await api.openTerminal(session, target.cols, target.rows, receive);
      if (eager) target.focus();
    } catch (error) {
      reportError(error);
    }
  }

  $effect(() => {
    void panel.window;
    if (!visible) return;
    const focus = eager;
    untrack(() => {
      if (host?.offsetParent) fit.fit();
      if (focus) terminal?.focus();
    });
  });

  $effect(() => {
    const { fontFamily, fontSize, scrollback } = app.settings.terminal;
    void app.settings.appearance.theme;
    // Wait until the new theme is on the page to read its colors.
    requestAnimationFrame(() => {
      if (!terminal) return;
      Object.assign(terminal.options, { fontFamily, fontSize, scrollback, theme: terminalTheme() });
      if (host?.offsetParent) fit.fit();
    });
  });

  /** Returns whether the terminal should process the key. */
  function handleShortcut(event: KeyboardEvent): boolean {
    if (event.type !== "keydown" || !event.ctrlKey || event.altKey) return true;
    const key = event.key.toLowerCase();
    if (key === "v") return false; // Let the webview paste.
    if (key === "c" && terminal?.hasSelection()) {
      event.preventDefault();
      // Only the window in use may write to it.
      panel.window.navigator.clipboard.writeText(terminal.getSelection()).catch(reportError);
      terminal.clearSelection();
      return false;
    }
    if (key === "f" && event.shiftKey) {
      event.preventDefault();
      openSearch();
      return false;
    }
    return true;
  }

  function openSearch() {
    searching = true;
    void tick().then(() => searchInput?.select());
  }

  function closeSearch() {
    searching = false;
    search.clearDecorations();
    terminal?.focus();
  }

  function searchKey(event: KeyboardEvent) {
    if (event.key === "Escape") closeSearch();
    else if (event.key === "Enter" && event.shiftKey) search.findPrevious(query);
    else if (event.key === "Enter") search.findNext(query);
  }
</script>

<section aria-label={t("terminal.label", { name: tab.profile.name })}>
  <div class="search">
    {#if searching}
      <input
        class="input"
        bind:this={searchInput}
        bind:value={query}
        aria-label={t("terminal.search")}
        placeholder={t("terminal.search")}
        oninput={() => search.findNext(query, { incremental: true })}
        onkeydown={searchKey}
      />
      <button
        class="icon-button"
        aria-label={t("terminal.searchPrevious")}
        onclick={() => search.findPrevious(query)}><Icon name="up" /></button
      >
      <button
        class="icon-button"
        aria-label={t("terminal.searchNext")}
        onclick={() => search.findNext(query)}><Icon name="down" /></button
      >
      <button class="icon-button" aria-label={t("dialog.close")} onclick={closeSearch}>
        <Icon name="close" />
      </button>
    {:else}
      <button
        class="icon-button"
        aria-label={t("terminal.search")}
        title="{t('terminal.search')} (Ctrl+Shift+F)"
        onclick={openSearch}
      >
        <Icon name="search" />
      </button>
    {/if}
  </div>
  <div class="host" bind:this={host}></div>
</section>

<style>
  section {
    position: relative;
    height: 100%;
    padding: 8px 4px 4px 12px;
    background: var(--term-background);
  }

  .host {
    height: 100%;
  }

  .search {
    position: absolute;
    z-index: 5;
    top: 6px;
    right: 18px;
    display: flex;
    gap: 2px;
    border-radius: var(--radius);
    background: var(--field);
  }

  .search .input {
    width: 220px;
  }
</style>
