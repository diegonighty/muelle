import type { Settings } from "./api";
import {
  type Group,
  type Node,
  buildLayout,
  describeLayout,
  group,
  groupOf,
  panelsOf,
  split,
} from "./layout";
import type { Pane, SessionTab, Side } from "./state.svelte";

export type PanelKind = "terminal" | Side;
export const PANEL_KINDS: readonly PanelKind[] = ["terminal", "local", "remote"];

/** Where panels wait while they are not in any window. */
const shelf = document.createElement("div");
shelf.hidden = true;
document.body.append(shelf);

/**
 * The terminal or one side of the files of a session.
 *
 * It is drawn once, in an element of its own that moves from place to place.
 * That is how a terminal keeps its text and its shell wherever it goes.
 */
export class Panel {
  readonly id: string;
  readonly host = document.createElement("div");
  /** Window it is in. Whatever watches its size has to start again there. */
  window = $state.raw<Window>(window);

  constructor(
    readonly tab: SessionTab,
    readonly kind: PanelKind,
  ) {
    this.id = `${tab.id}:${kind}`;
    this.host.className = "panel-host";
    shelf.append(this.host);
  }

  /** What it lists, if it is one side of the files. */
  get pane(): Pane | null {
    return this.kind === "terminal" ? null : this.tab.pane(this.kind);
  }

  /** Moves into an element. Returns how to leave it. */
  place(slot: Element) {
    this.#move(slot);
    return () => {
      // It may have gone somewhere else already.
      if (this.host.parentElement === slot) this.#move(shelf);
    };
  }

  #move(parent: Element) {
    // Leaving the page forgets how far everything was scrolled.
    const scrolled = [...this.host.querySelectorAll("*")]
      .filter((element) => element.scrollTop > 0)
      .map((element) => ({ element, top: element.scrollTop }));
    parent.append(this.host);
    for (const { element, top } of scrolled) element.scrollTop = top;
    this.window = this.host.ownerDocument.defaultView ?? window;
  }
}

/** A place where panels are arranged: a tab, or a window of its own. */
export class Area {
  readonly id = crypto.randomUUID();
  root = $state.raw<Node | null>(null);
  /** Group that covers the others. */
  maximized = $state<string | null>(null);

  /** The session whose tab this is, if it is one. */
  constructor(readonly home: SessionTab | null) {}

  has(panel: Panel): boolean {
    return groupOf(this.root, panel.id) !== undefined;
  }

  toggleMaximized(target: Group) {
    this.maximized = this.maximized === target.id ? null : target.id;
  }
}

export type Preset = "stacked" | "side" | "columns" | "terminal" | "files";
export const PRESETS: readonly Preset[] = ["stacked", "side", "columns", "terminal", "files"];

/** Arranges the panels of a session in one of the usual ways. */
export function preset(name: Preset, tab: SessionTab, terminalShare = 0.5): Node {
  const { terminal, local, remote } = tab.panels;
  const one = (panel: Panel) => group([panel.id]);
  const files = split("row", [
    { node: one(local), size: 0.5 },
    { node: one(remote), size: 0.5 },
  ]);
  switch (name) {
    case "terminal":
      return one(terminal);
    case "files":
      return files;
    case "columns":
      return split("row", [
        { node: one(local), size: 1 / 3 },
        { node: one(terminal), size: 1 / 3 },
        { node: one(remote), size: 1 / 3 },
      ]);
    case "side":
      return split("row", [
        { node: files, size: 1 - terminalShare },
        { node: one(terminal), size: terminalShare },
      ]);
    case "stacked":
      return split("column", [
        { node: one(terminal), size: terminalShare },
        { node: files, size: 1 - terminalShare },
      ]);
  }
}

/** How a new session starts: as the last one was left. */
export function firstLayout(tab: SessionTab, appearance: Settings["appearance"]): Node {
  const { arrangement, view, layout, splitRatio } = appearance;
  const saved =
    arrangement &&
    buildLayout(arrangement, (name) => PANEL_KINDS.find((kind) => kind === name) && tab.panels[name as PanelKind].id);
  return saved ?? preset(view === "both" ? layout : view, tab, splitRatio);
}

/** Describes the arrangement of a tab, if it is only made of its own panels. */
export function ownArrangement(area: Area) {
  const { home, root } = area;
  if (!home || !root) return null;
  const kinds = new Map(PANEL_KINDS.map((kind) => [home.panels[kind].id, kind]));
  if (!panelsOf(root).every((id) => kinds.has(id))) return null;
  return describeLayout(root, (id) => kinds.get(id) ?? "");
}
