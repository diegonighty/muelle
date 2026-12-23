// Moving panels between areas and windows.
import { Webview } from "@tauri-apps/api/webview";
import { Window as TauriWindow } from "@tauri-apps/api/window";
import { mount, tick, unmount } from "svelte";
import PanelWindow from "../components/PanelWindow.svelte";
import { reportError } from "./dialogs.svelte";
import { listenForExternalFiles } from "./drag.svelte";
import { t } from "./i18n.svelte";
import {
  type Node,
  type Target,
  activate,
  grid,
  group,
  groupOf,
  groupsOf,
  insert,
  panelsOf,
  remove,
} from "./layout";
import { morph } from "./motion";
import { Area, PANEL_KINDS, type Panel, type Preset, ownArrangement, preset } from "./panels.svelte";
import { type SessionTab, app } from "./state.svelte";
import { View, views } from "./views.svelte";

/** Size of a new window, if it has nothing to copy it from. */
const WINDOW_SIZE = { width: 900, height: 600 };

/** How to close each window, once it is empty. */
const closers = new Map<View, () => void>();

export function areas(): Area[] {
  const separate = views.all.flatMap((view) => view.area ?? []);
  return [...app.sessions.map((tab) => tab.area), ...separate];
}

export const areaOf = (panel: Panel): Area | undefined =>
  areas().find((area) => area.has(panel));

export function panelOf(id: string): Panel | undefined {
  for (const tab of app.sessions) {
    for (const kind of PANEL_KINDS) if (tab.panels[kind].id === id) return tab.panels[kind];
  }
  return undefined;
}

export const panelsIn = (node: Node | null): Panel[] =>
  panelsOf(node).flatMap((id) => panelOf(id) ?? []);

/** Whether a panel can be seen, or could if nothing was maximized. */
export function isShown(panel: Panel): boolean {
  const area = areaOf(panel);
  if (!area || groupOf(area.root, panel.id)?.active !== panel.id) return false;
  return area.home === null || area.home === app.active;
}

/** Takes panels away from wherever they are. */
function take(ids: readonly string[]) {
  for (const area of areas()) {
    const root = remove(area.root, ids);
    if (root !== area.root) set(area, root);
  }
}

function set(area: Area, root: Node | null) {
  area.root = root;
  if (!groupsOf(root).some((each) => each.id === area.maximized)) area.maximized = null;
}

/** After every change: closes empty windows and remembers the arrangement. */
function settle(changed?: Area) {
  for (const view of views.all) if (view.area && !view.area.root) closers.get(view)?.();
  if (changed) remember(changed);
}

/** The next connection starts like the last one that was arranged. */
export function remember(area: Area) {
  const { home } = area;
  const arrangement = ownArrangement(area);
  if (!home || !arrangement) return;
  // Panels that are somewhere else are not hidden.
  const elsewhere = PANEL_KINDS.some((kind) => {
    const place = areaOf(home.panels[kind]);
    return place !== undefined && place !== area;
  });
  if (elsewhere) return;
  app.settings.appearance.arrangement = arrangement;
  app.saveSettingsSoon();
}

/** Applies a change, moving the panels of the main window smoothly. */
function rearrange(changed: Area, update: () => void) {
  const apply = () => {
    update();
    settle(changed);
  };
  // Only one document can take part in the movement.
  if (views.all.length > 1) apply();
  else morph(apply);
}

/** Moves part of a layout, or one that is not anywhere yet. */
export function move(part: Node, area: Area, target: Target) {
  const ids = panelsOf(part);
  const own = groupsOf(area.root).find((each) => each.id === target.group);
  const alone = own?.panels.every((id) => ids.includes(id));
  // Dropped where it was.
  if (own && alone) return;
  let { index } = target;
  if (own && index !== undefined) {
    // Places are counted without what is about to leave.
    index -= own.panels.slice(0, index).filter((id) => ids.includes(id)).length;
  }
  rearrange(area, () => {
    take(ids);
    set(area, insert(area.root, part, { ...target, ...(index !== undefined && { index }) }));
    area.maximized = null;
  });
}

export function show(panel: Panel) {
  const area = areaOf(panel);
  if (area) area.root = activate(area.root, panel.id);
}

/** Puts a panel in the tab of its session, close to where it usually is. */
function placeAtHome(panel: Panel) {
  const { area, panels } = panel.tab;
  const beside = panel.kind === "local" ? panels.remote : panels.local;
  const neighbor = panel.kind === "terminal" ? undefined : groupOf(area.root, beside.id);
  const target: Target = neighbor
    ? { group: neighbor.id, zone: panel.kind === "local" ? "left" : "right" }
    : { group: null, zone: panel.kind === "terminal" ? "top" : "bottom" };
  set(area, insert(area.root, group([panel.id]), target));
}

export function bringHome(panel: Panel) {
  rearrange(panel.tab.area, () => {
    take([panel.id]);
    placeAtHome(panel);
  });
}

/** Whether something of a session is in the tab of another one or in a window. */
export const isScattered = (tab: SessionTab): boolean =>
  PANEL_KINDS.some((kind) => {
    const area = areaOf(tab.panels[kind]);
    return area !== undefined && area !== tab.area;
  });

/** Brings back every panel of a session that is somewhere else. */
export function gather(tab: SessionTab) {
  rearrange(tab.area, () => {
    const away = PANEL_KINDS.map((kind) => tab.panels[kind]).filter((panel) => {
      const area = areaOf(panel);
      return area !== undefined && area !== tab.area;
    });
    take(away.map((panel) => panel.id));
    away.forEach(placeAtHome);
  });
}

/** Hides a panel. Its shell or its folder go on, and it can be shown again. */
export function hide(panel: Panel) {
  const area = areaOf(panel);
  if (area) rearrange(area, () => take([panel.id]));
}

/** Arranges the panels of a session. Those of others go back to their tabs. */
export function arrange(tab: SessionTab, name: Preset) {
  rearrange(tab.area, () => {
    sendGuestsHome(tab.area, []);
    const root = preset(name, tab);
    take(panelsOf(root));
    set(tab.area, root);
  });
}

function sendGuestsHome(area: Area, staying: readonly Panel[]) {
  const guests = panelsIn(area.root).filter(
    (panel) => panel.tab.area !== area && !staying.includes(panel),
  );
  take(guests.map((panel) => panel.id));
  guests.forEach(placeAtHome);
}

/** Shows the terminals of every server together, in the tab of one of them. */
export function gridOfTerminals(tab: SessionTab) {
  rearrange(tab.area, () => {
    const terminals = app.sessions.map((session) => session.panels.terminal);
    sendGuestsHome(tab.area, terminals);
    take(terminals.map((panel) => panel.id));
    set(tab.area, grid(terminals.map((panel) => group([panel.id]))));
  });
}

/** Called when a session ends for good. */
export function forget(tab: SessionTab) {
  sendGuestsHome(tab.area, []);
  take(PANEL_KINDS.map((kind) => tab.panels[kind].id));
  settle();
}

/** Moves part of a layout to a new window, under the pointer. */
export function detach(part: Node) {
  const [first] = groupsOf(part);
  if (!first) return;
  const label = `panel-${crypto.randomUUID()}`;
  const box = panelOf(first.active)?.host.getBoundingClientRect();
  const width = Math.round((part.type === "group" && box?.width) || WINDOW_SIZE.width);
  const height = Math.round((part.type === "group" && box?.height) || WINDOW_SIZE.height);
  // The label travels in the address: see src-tauri/src/windows.rs.
  const child = window.open(
    `about:blank#${label}`,
    label,
    `popup,width=${width},height=${height}`,
  );
  if (!child) return reportError(t("panel.windowFailed"));

  const page = child.document;
  page.documentElement.lang = document.documentElement.lang;
  for (const style of document.head.querySelectorAll('style, link[rel="stylesheet"]')) {
    page.head.append(page.importNode(style, true));
  }
  const target = page.createElement("div");
  target.id = "app";
  page.body.append(target);

  const area = new Area(null);
  const view = new View(label, child, area);
  const content = mount(PanelWindow, { target, props: { view, area } });
  const frame = systemWindow(view);
  const listening = [
    // The system asks first, and the panels leave before the window does.
    frame.onCloseRequested((event) => {
      event.preventDefault();
      dissolve(view);
    }),
    listenForExternalFiles(view),
  ];
  closers.set(view, () => void close());

  async function close() {
    closers.delete(view);
    views.remove(view);
    // Whatever was here is in its new place after this.
    await tick();
    await unmount(content);
    for (const stop of listening) stop.then((unlisten) => unlisten()).catch(() => {});
    await frame.destroy().catch(reportError);
  }

  views.add(view);
  take(panelsOf(part));
  set(area, part);
  settle();
}

/** The window of the system that a view is in. */
export function systemWindow(view: View): TauriWindow {
  // Without `skip`, it would create another window with that name.
  return new TauriWindow(view.label, { skip: true } as object);
}

export const systemWebview = (view: View): Webview =>
  new Webview(systemWindow(view), view.label, { skip: true } as never);

/** Sends everything in a window back to the tabs, which closes it. */
export function dissolve(view: View) {
  const { area } = view;
  if (!area) return;
  const { root } = area;
  const panels = panelsIn(root);
  const [first] = panels;
  const home = first?.tab.area;
  if (home && !home.root && panels.every((panel) => panel.tab.area === home)) {
    // Nothing else is there, so it can stay arranged as it is.
    set(area, null);
    set(home, root);
  } else {
    take(panels.map((panel) => panel.id));
    panels.forEach(placeAtHome);
  }
  settle(home);
  if (first) app.activeId = first.tab.id;
}
