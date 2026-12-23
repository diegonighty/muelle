<script lang="ts">
  import { type Entry, api, asError } from "../lib/api";
  import { dialogs, reportError } from "../lib/dialogs.svelte";
  import { beginDrag, drag } from "../lib/drag.svelte";
  import { describe } from "../lib/errors";
  import { formatBytes, formatDate, formatMode } from "../lib/format";
  import { language, t, tn } from "../lib/i18n.svelte";
  import { pop, slideFolder } from "../lib/motion";
  import { folderDepth, joinPath } from "../lib/paths";
  import { emptySelection, select } from "../lib/selection";
  import type { Panel } from "../lib/panels.svelte";
  import { type Side, app, selectedSources } from "../lib/state.svelte";
  import { views } from "../lib/views.svelte";
  import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";
  import Icon from "./Icon.svelte";

  const ROW_HEIGHT = 26;
  /** Rows drawn beyond the visible ones, so that scrolling shows no gaps. */
  const OVERSCAN = 8;
  type Column = "name" | "size" | "modified";

  let { panel, side }: { panel: Panel; side: Side } = $props();
  const tab = $derived(panel.tab);
  const pane = $derived(tab.pane(side));
  /** `undefined` while there is no connection. */
  const place = $derived(side === "local" ? null : (tab.session ?? undefined));
  const usable = $derived(place !== undefined);
  const label = $derived(side === "local" ? t("files.local") : tab.profile.name);

  let list = $state<HTMLElement>();
  let rows = $state<HTMLElement>();
  let scrollTop = $state(0);
  let height = $state(0);
  let sort = $state<{ column: Column; descending: boolean }>({ column: "name", descending: false });
  let menu = $state<{ x: number; y: number } | null>(null);

  const collator = $derived(new Intl.Collator(language(), { numeric: true }));
  const entries = $derived.by(() => {
    const visible = (pane.listing?.entries ?? []).filter(
      (entry) => app.settings.general.showHidden || !entry.hidden,
    );
    const compare = {
      name: () => 0,
      size: (a: Entry, b: Entry) => a.size - b.size,
      modified: (a: Entry, b: Entry) => (a.modified ?? 0) - (b.modified ?? 0),
    }[sort.column];
    const sign = sort.descending ? -1 : 1;
    const folder = (entry: Entry) => Number(entry.kind === "directory");
    return visible.toSorted(
      (a, b) =>
        folder(b) - folder(a) || sign * (compare(a, b) || collator.compare(a.name, b.name)),
    );
  });
  const names = $derived(entries.map((entry) => entry.name));
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const last = $derived(Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN);
  const isDragged = $derived(drag.current?.from === panel);
  const dropping = $derived(drag.current?.over === panel ? drag.current : null);

  // A different folder starts at its top, and slides in from its side.
  let previous: string | undefined;
  $effect(() => {
    const path = pane.listing?.path;
    if (!list || path === undefined || path === previous) return;
    list.scrollTop = 0;
    if (previous !== undefined && rows) slideFolder(rows, folderDepth(previous, path));
    previous = path;
  });

  $effect(() => {
    if (side === "remote" && tab.follow && tab.shellDirectory && tab.session) {
      void tab.remote.load(tab.shellDirectory);
    }
  });

  /** Watches the height of the list, from the window it is in. */
  function measure(element: HTMLElement) {
    const page = panel.window as Window & typeof globalThis;
    const observer = new page.ResizeObserver(() => (height = element.clientHeight));
    observer.observe(element);
    return () => observer.disconnect();
  }

  function toggleSort(column: Column) {
    sort = { column, descending: sort.column === column && !sort.descending };
  }

  function activate(entry: Entry) {
    if (!pane.listing) return;
    const path = joinPath(pane.listing.path, entry.name);
    if (entry.kind === "directory") {
      stopFollowing();
      void pane.load(path);
    } else if (entry.kind === "file") {
      void openFile(entry);
    }
  }

  /** Opens a file with the chosen editor. Saving one of the server uploads it. */
  async function openFile(entry: Entry) {
    if (place === undefined || !pane.listing) return;
    // Without an editor of choice, let the person pick a program each time.
    if (side === "local" && app.openWith && !app.settings.editing.editor) return openWith(entry);
    try {
      await api.editFile(place, joinPath(pane.listing.path, entry.name));
    } catch (error) {
      // Cancelling the download in the queue is not a problem to report.
      if (asError(error).code !== "cancelled") reportError(error);
    }
  }

  function openWith(entry: Entry) {
    if (!pane.listing) return;
    const { label } = views.of(panel.host);
    api.openWith(label, joinPath(pane.listing.path, entry.name)).catch(reportError);
  }

  function goUp() {
    if (!pane.listing?.parent) return;
    stopFollowing();
    void pane.load(pane.listing.parent);
  }

  function travel(way: "back" | "forward") {
    stopFollowing();
    void pane.travel(way);
  }

  /** Going somewhere else by hand ends following the terminal. */
  function stopFollowing() {
    if (side === "remote") tab.follow = false;
  }

  function press(event: PointerEvent, entry: Entry) {
    if (event.button !== 0) return;
    const keys = { toggle: event.ctrlKey || event.metaKey, range: event.shiftKey };
    const wasSelected = pane.selection.names.has(entry.name);
    // Pressing one of several selected rows may be the start of a drag.
    if (!wasSelected || keys.toggle || keys.range) {
      pane.selection = select(names, pane.selection, entry.name, keys);
    }
    beginDrag(event, panel, () => selectedSources(pane));
  }

  function click(event: MouseEvent, entry: Entry) {
    if (event.ctrlKey || event.metaKey || event.shiftKey) return;
    pane.selection = select(names, pane.selection, entry.name, { toggle: false, range: false });
  }

  function openMenu(event: MouseEvent, entry: Entry | null) {
    event.preventDefault();
    event.stopPropagation();
    if (entry && !pane.selection.names.has(entry.name)) {
      pane.selection = select(names, pane.selection, entry.name, { toggle: false, range: false });
    }
    menu = { x: event.clientX, y: event.clientY };
  }

  function menuItems(): MenuItem[] {
    const chosen = entries.filter((entry) => pane.selection.names.has(entry.name));
    const only = chosen.length === 1 ? chosen[0] : undefined;
    const items: MenuItem[] = [];
    if (only?.kind === "directory") {
      items.push({ label: t("files.open"), run: () => activate(only) });
    }
    if (only?.kind === "file") {
      items.push({ label: t("files.open"), run: () => activate(only) });
      if (side === "local" && app.openWith) {
        items.push({ label: t("files.openWith"), run: () => openWith(only) });
      }
    }
    if (only) items.push({ label: t("files.rename"), run: () => void rename(only.name) });
    items.push({ label: t("files.newFolder"), run: () => void createFolder() });
    items.push({ label: t("files.refresh"), run: () => void pane.refresh() });
    if (chosen.length > 0) {
      items.push({ label: t("files.delete"), danger: true, run: () => void remove() });
    }
    return items;
  }

  async function change(work: Promise<void>) {
    try {
      await work;
    } catch (error) {
      reportError(error);
    }
    await pane.refresh();
  }

  // The place is read before asking anything: the session may end meanwhile, and
  // nothing must ever happen somewhere else.
  async function createFolder() {
    const [target, { path }] = [place, pane];
    if (target === undefined) return;
    const answer = await dialogs.ask({
      kind: "prompt",
      title: t("files.newFolder"),
      label: t("files.folderName"),
      value: "",
      confirm: t("files.create"),
    });
    if (answer) await change(api.createDirectory(target, path, answer.text));
  }

  async function rename(name: string) {
    const [target, { path }] = [place, pane];
    if (target === undefined) return;
    const answer = await dialogs.ask({
      kind: "prompt",
      title: t("files.renameTitle", { name }),
      label: t("files.newName"),
      value: name,
      confirm: t("files.rename"),
    });
    if (answer && answer.text !== name) {
      await change(api.rename(target, path, name, answer.text));
    }
  }

  async function remove() {
    const [target, { path }] = [place, pane];
    if (target === undefined) return;
    const targets = names.filter((name) => pane.selection.names.has(name));
    if (targets.length === 0) return;
    if (app.settings.general.confirmDelete) {
      const answer = await dialogs.ask({
        kind: "confirm",
        title: tn("files.deleteTitle", targets.length, { name: targets[0] ?? "" }),
        body: t(side === "remote" ? "files.deleteRemote" : "files.deleteLocal"),
        confirm: t("files.delete"),
        danger: true,
      });
      if (!answer) return;
    }
    await change(api.delete(target, path, targets));
  }

  function moveCursor(step: number, extend: boolean) {
    const current = pane.selection.cursor ? names.indexOf(pane.selection.cursor) : -1;
    const next = Math.min(names.length - 1, Math.max(0, current + step));
    const name = names[next];
    if (name === undefined || !list) return;
    pane.selection = select(names, pane.selection, name, { toggle: false, range: extend });
    const top = next * ROW_HEIGHT;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + ROW_HEIGHT > list.scrollTop + height) list.scrollTop = top + ROW_HEIGHT - height;
  }

  function navigate(event: KeyboardEvent) {
    const page = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
    const cursor = entries.find((entry) => entry.name === pane.selection.cursor);
    const actions: Record<string, () => void> = {
      ArrowDown: () => moveCursor(1, event.shiftKey),
      ArrowUp: () => moveCursor(-1, event.shiftKey),
      PageDown: () => moveCursor(page, event.shiftKey),
      PageUp: () => moveCursor(-page, event.shiftKey),
      Home: () => moveCursor(-names.length, event.shiftKey),
      End: () => moveCursor(names.length, event.shiftKey),
      Enter: () => cursor && activate(cursor),
      Backspace: goUp,
      Delete: () => void remove(),
      F2: () => cursor && void rename(cursor.name),
      F4: () => cursor?.kind === "file" && void openFile(cursor),
      F5: () => void pane.refresh(),
      Escape: () => (pane.selection = emptySelection()),
    };
    if (event.altKey) {
      const moves: Record<string, () => void> = {
        ArrowLeft: () => travel("back"),
        ArrowRight: () => travel("forward"),
        ArrowUp: goUp,
      };
      const move = moves[event.key];
      if (!move) return;
      event.preventDefault();
      return move();
    }
    const isSelectAll = event.key.toLowerCase() === "a" && (event.ctrlKey || event.metaKey);
    const action = isSelectAll
      ? () => (pane.selection = { ...pane.selection, names: new Set(names) })
      : actions[event.key];
    if (!action) return;
    event.preventDefault();
    action();
  }

  function submitPath(event: SubmitEvent) {
    event.preventDefault();
    const data = new FormData(event.currentTarget as HTMLFormElement);
    void pane.load(String(data.get("path")));
  }
</script>

<section class={side} data-files={panel.id}>
  <header>
    <div class="places">
      <button
        class="icon-button"
        aria-label={t("files.back")}
        title={t("files.back")}
        disabled={!usable || pane.back.length === 0}
        onclick={() => travel("back")}><Icon name="left" /></button
      >
      <button
        class="icon-button"
        aria-label={t("files.forward")}
        title={t("files.forward")}
        disabled={!usable || pane.forward.length === 0}
        onclick={() => travel("forward")}><Icon name="right" /></button
      >
      <button
        class="icon-button"
        aria-label={t("files.up")}
        title={t("files.up")}
        disabled={!usable || !pane.listing?.parent}
        onclick={goUp}><Icon name="up" /></button
      >
      <button
        class="icon-button"
        aria-label={t("files.refresh")}
        title={t("files.refresh")}
        disabled={!usable}
        onclick={pane.refresh}><Icon name="refresh" /></button
      >
      {#if side === "local" && app.roots.length > 1}
        <select
          class="drive"
          aria-label={t("files.drive")}
          value={app.roots.find((root) => pane.path.toUpperCase().startsWith(root))}
          onchange={(event) => pane.load(event.currentTarget.value)}
        >
          {#each app.roots as root (root)}<option value={root}>{root.slice(0, 2)}</option>{/each}
        </select>
      {/if}
      <form class="grow" onsubmit={submitPath}>
        <input
          class="input mono"
          name="path"
          value={pane.path}
          disabled={!usable}
          aria-label={t("files.path", { name: label })}
          spellcheck="false"
        />
      </form>
      {#if side === "remote"}
        {const followLabel = $derived(t(tab.shellDirectory ? "files.follow" : "files.followUnavailable"))}
        <button
          class="icon-button"
          aria-pressed={tab.follow}
          aria-label={followLabel}
          title={followLabel}
          disabled={!tab.shellDirectory}
          onclick={() => (tab.follow = !tab.follow)}><Icon name="link" /></button
        >
      {/if}
      <button
        class="icon-button"
        aria-label={t("files.newFolder")}
        title={t("files.newFolder")}
        disabled={!usable || !pane.listing}
        onclick={createFolder}><Icon name="folderPlus" /></button
      >
    </div>
  </header>

  <div class="columns row">
    {#each ["name", "size", "modified"] as const as column (column)}
      <button class={column} onclick={() => toggleSort(column)}>
        {t(`files.${column}`)}
        {#if sort.column === column}<Icon name={sort.descending ? "down" : "up"} />{/if}
      </button>
    {/each}
    {#if side === "remote"}<span class="mode">{t("files.permissions")}</span>{/if}
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="list"
    bind:this={list}
    {@attach measure}
    role="listbox"
    tabindex="0"
    aria-label={t("files.list", { name: label })}
    aria-multiselectable="true"
    aria-busy={pane.loading}
    onscroll={(event) => (scrollTop = event.currentTarget.scrollTop)}
    onkeydown={navigate}
    oncontextmenu={(event) => openMenu(event, null)}
    onpointerdown={(event) => {
      if (event.target === event.currentTarget) pane.selection = emptySelection();
    }}
  >
    {#if pane.error}
      <div class="message">
        <p>{describe(pane.error)}</p>
        {#if usable}
          <button class="button" onclick={pane.refresh}>{t("files.retry")}</button>
        {/if}
      </div>
    {:else if !pane.listing}
      <p class="message muted">{pane.loading ? t("files.loading") : ""}</p>
    {:else if entries.length === 0}
      <p class="message muted">{t("files.empty")}</p>
    {:else}
      <div bind:this={rows} style:height="{entries.length * ROW_HEIGHT}px">
        <div style:transform="translateY({first * ROW_HEIGHT}px)">
          {#each entries.slice(first, last) as entry (entry.name)}
            <!-- The list handles the keyboard for all of its options. -->
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
            <div
              class={[
                "row entry",
                {
                  selected: pane.selection.names.has(entry.name),
                  cursor: pane.selection.cursor === entry.name,
                  faint: entry.hidden,
                  fresh: pane.fresh.has(entry.name),
                  dragged: isDragged && pane.selection.names.has(entry.name),
                },
              ]}
              role="option"
              aria-selected={pane.selection.names.has(entry.name)}
              onpointerdown={(event) => press(event, entry)}
              onclick={(event) => click(event, entry)}
              ondblclick={() => activate(entry)}
              oncontextmenu={(event) => openMenu(event, entry)}
            >
              <span class="name {entry.kind}">
                <Icon name={entry.kind === "directory" ? "folder" : entry.link ? "link" : "file"} />
                <span class="ellipsis" title={entry.name}>{entry.name}</span>
              </span>
              <span class="size">
                {entry.kind === "file" ? formatBytes(entry.size, language()) : ""}
              </span>
              <span class="modified">{formatDate(entry.modified, language())}</span>
              {#if side === "remote"}<span class="mode">{formatMode(entry.mode)}</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>

  <footer class="muted">
    {pane.selection.names.size > 0
      ? tn("files.selected", pane.selection.names.size)
      : pane.listing
        ? tn("files.count", entries.length)
        : ""}
    {#if pane.listing?.freeBytes}
      <span class="free">
        {t("files.free", { size: formatBytes(pane.listing.freeBytes, language()) })}
      </span>
    {/if}
  </footer>

  {#if dropping}
    <div class="drop" aria-hidden="true" transition:pop={{ duration: 140 }}>
      <Icon name={side === "remote" ? "up" : "down"} />
      <strong>
        {tn(side === "remote" ? "drop.upload" : "drop.download", dropping.sources.length)}
      </strong>
      <code class="ellipsis">{pane.path}</code>
    </div>
  {/if}
</section>

{#if menu}
  <ContextMenu
    x={menu.x}
    y={menu.y}
    items={menuItems()}
    onclose={() => {
      menu = null;
      list?.focus();
    }}
  />
{/if}

<style>
  section {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
  }

  .local {
    --accent: var(--local);
    --tint: var(--local-tint);
  }

  .remote {
    --accent: var(--remote);
    --tint: var(--remote-tint);
  }

  header {
    padding: 5px 6px 6px;
  }

  .places {
    display: flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
  }

  header .input {
    padding: 4px 9px;
    border-color: var(--line);
    font-size: 12px;
  }

  .drive {
    padding: 4px 2px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--field);
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 76px 130px;
    align-items: center;
    gap: 10px;
    height: 26px;
    padding: 0 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .remote .row {
    grid-template-columns: minmax(0, 1fr) 76px 130px 84px;
  }

  .columns {
    border-bottom: 1px solid var(--line);
    /* Matches the scrollbar of the list below. */
    scrollbar-gutter: stable;
    overflow: hidden;
    font-size: 12px;
  }

  .columns button {
    padding: 2px 0;
  }

  .columns button:hover {
    background: none;
    color: var(--text);
  }

  .columns .name {
    justify-content: flex-start;
  }

  .size,
  .modified {
    justify-content: flex-end;
    text-align: right;
  }

  .entry .mode {
    font: 11.5px var(--font-mono);
  }

  .list {
    flex: 1;
    overflow: hidden auto;
    scrollbar-gutter: stable;
  }

  .entry .name {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--text);
  }

  .entry .name :global(svg) {
    color: var(--muted);
  }

  .entry .directory :global(svg) {
    color: var(--accent);
  }

  .faint .name {
    color: var(--muted);
  }

  .entry:hover {
    background: var(--hover);
  }

  .entry {
    transition: opacity 160ms;
  }

  .entry.dragged {
    opacity: 0.45;
  }

  /* Fades out over the row, so it works for selected ones too. */
  .entry.fresh {
    animation: arrive 1200ms ease-out;
  }

  @keyframes arrive {
    from {
      box-shadow: inset 3px 0 var(--accent);
      background: var(--tint);
    }
  }

  .entry.selected {
    background: var(--tint);
    color: var(--text);
  }

  .list:focus-visible {
    outline: none;
  }

  .list:focus-visible .cursor {
    outline: 1.5px solid var(--accent);
    outline-offset: -1.5px;
  }

  .message {
    display: grid;
    justify-items: center;
    gap: 10px;
    padding: 28px 16px;
    text-align: center;
    overflow-wrap: anywhere;
  }

  footer {
    display: flex;
    justify-content: space-between;
    min-height: 28px;
    padding: 5px 12px;
    border-top: 1px solid var(--line);
    font-size: 12px;
  }

  .drop {
    position: absolute;
    inset: 46px 5px 33px;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 4px;
    border: 2px solid var(--accent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--tint) 92%, transparent);
    pointer-events: none;
  }

  .drop :global(svg) {
    animation: nudge 900ms ease-in-out infinite alternate;
    width: 28px;
    height: 28px;
    color: var(--accent);
  }

  @keyframes nudge {
    to {
      transform: translateY(-5px);
    }
  }

  .drop strong {
    font-size: 15px;
    font-weight: 600;
  }

  .drop code {
    max-width: 90cqw;
    color: var(--accent);
    font: 12.5px var(--font-mono);
  }

  @container (width < 560px) {
    .mode {
      display: none;
    }

    .remote .row {
      grid-template-columns: minmax(0, 1fr) 76px 130px;
    }
  }

  @container (width < 400px) {
    .modified {
      display: none;
    }

    .row,
    .remote .row {
      grid-template-columns: minmax(0, 1fr) 70px;
    }
  }
</style>
