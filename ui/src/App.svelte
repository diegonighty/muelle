<script lang="ts">
  import DialogHost from "./components/DialogHost.svelte";
  import DragImage from "./components/DragImage.svelte";
  import ProfileForm from "./components/ProfileForm.svelte";
  import SessionView from "./components/SessionView.svelte";
  import SettingsView from "./components/SettingsView.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import TransferQueue from "./components/TransferQueue.svelte";
  import Welcome from "./components/Welcome.svelte";
  import WindowControls from "./components/WindowControls.svelte";
  import { reportError } from "./lib/dialogs.svelte";
  import { listenForExternalFiles } from "./lib/drag.svelte";
  import { app } from "./lib/state.svelte";

  let ready = $state(false);

  $effect(() => {
    app.start().then(() => (ready = true), reportError);
    const stop = listenForExternalFiles();
    return () => void stop.then((unlisten) => unlisten());
  });

  $effect(() => {
    if (ready) document.documentElement.dataset.theme = app.settings.appearance.theme;
  });

  // The webview's own menu offers actions, such as reloading, that would lose
  // every session. Text fields and the terminal keep it for copy and paste.
  function hideBrowserMenu(event: MouseEvent) {
    const target = event.target as Element;
    if (!target.closest("input, .xterm")) event.preventDefault();
  }
</script>

<svelte:window oncontextmenu={hideBrowserMenu} />

{#if ready}
  <div class="window">
    <TitleBar />
    <Sidebar />
    <main>
      {#each app.sessions as tab (tab.id)}
        <SessionView {tab} visible={tab === app.active} />
      {/each}
      {#if app.active?.kind === "form"}
        {#key app.active.id}<ProfileForm tab={app.active} />{/key}
      {:else if app.active?.kind === "settings"}
        <SettingsView tab={app.active} />
      {:else if !app.active}
        <Welcome />
      {/if}
      {#if app.sessions.length > 0 || app.transfers.size > 0}<TransferQueue />{/if}
    </main>
  </div>
{:else}
  <!-- Whatever goes wrong at the start, the window can be moved and closed. -->
  <header data-tauri-drag-region><WindowControls /></header>
{/if}
<DragImage />
<DialogHost />

<style>
  .window {
    display: grid;
    grid-template: 44px minmax(0, 1fr) / 224px minmax(0, 1fr);
    height: 100%;
  }

  header {
    display: flex;
    justify-content: flex-end;
    height: 44px;
  }

  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }
</style>
