// Dragging panels and tabs to rearrange them.
import { areas, detach, move } from "./dock.svelte";
import { type Spot, THRESHOLD_PX, findSpot, isInside } from "./drag.svelte";
import { type Edge, type Node, type Target, group, panelsOf } from "./layout";
import type { Area, Panel } from "./panels.svelte";
import { type Tab, SessionTab, app } from "./state.svelte";
import { type View, views } from "./views.svelte";

/** Distance to the edge of an area that means the whole edge. */
const OUTER_PX = 14;
/** Part of a group, at each side, that means next to it. */
const EDGE_SHARE = 0.28;
/** Time over a tab that opens it. */
const OPEN_TAB_MS = 450;

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface Landing {
  area: Area;
  target: Target;
  /** Where it would be, in the window. */
  box: Box;
}

interface PanelDrag {
  label: string;
  view: View;
  x: number;
  y: number;
  landing: Landing | null;
  /** Whether letting go opens a new window. */
  outside: boolean;
}

export const panelDrag = $state<{ current: PanelDrag | null }>({ current: null });

const boxOf = (element: Element): Box => {
  const { left, top, width, height } = element.getBoundingClientRect();
  return { left, top, width, height };
};

function half(box: Box, edge: Edge, share = 0.5): Box {
  const width = edge === "left" || edge === "right" ? box.width * share : box.width;
  const height = edge === "top" || edge === "bottom" ? box.height * share : box.height;
  return {
    left: edge === "right" ? box.left + box.width - width : box.left,
    top: edge === "bottom" ? box.top + box.height - height : box.top,
    width,
    height,
  };
}

/** Finds the closest edge, and how far it is in each unit asked for. */
function closestEdge(box: Box, x: number, y: number, relative: boolean): [Edge, number] {
  const [width, height] = relative ? [box.width, box.height] : [1, 1];
  const distances: [Edge, number][] = [
    ["left", (x - box.left) / width],
    ["right", (box.left + box.width - x) / width],
    ["top", (y - box.top) / height],
    ["bottom", (box.top + box.height - y) / height],
  ];
  return distances.reduce((best, next) => (next[1] < best[1] ? next : best));
}

function landingAt({ view, x, y }: Spot): Landing | null {
  const element = view.window.document.elementFromPoint(x, y);
  const dock = element?.closest<HTMLElement>("[data-area]");
  const area = areas().find((each) => each.id === dock?.dataset.area);
  if (!dock || !area) return null;
  const whole = boxOf(dock);
  const box = element?.closest<HTMLElement>("[data-group]");
  if (!box) return { area, target: { group: null, zone: "right" }, box: whole };
  const id = box.dataset.group ?? null;

  const strip = element?.closest("[data-strip]");
  if (strip) {
    const tabs = [...strip.querySelectorAll("[data-panel]")].map(boxOf);
    const index = tabs.filter((tab) => x > tab.left + tab.width / 2).length;
    const left = tabs[index]?.left ?? (tabs.at(-1)?.left ?? 0) + (tabs.at(-1)?.width ?? 0);
    const line = { left: left - 1, top: boxOf(strip).top, width: 3, height: boxOf(strip).height };
    return { area, target: { group: id, zone: "center", index }, box: line };
  }
  const [outer, distance] = closestEdge(whole, x, y, false);
  if (distance < OUTER_PX) {
    return { area, target: { group: null, zone: outer }, box: half(whole, outer, 1 / 3) };
  }
  const place = boxOf(box);
  const [edge, share] = closestEdge(place, x, y, true);
  return share < EDGE_SHARE
    ? { area, target: { group: id, zone: edge }, box: half(place, edge) }
    : { area, target: { group: id, zone: "center" }, box: place };
}

interface Handlers {
  label: string;
  /** Called while inside of a window. Returns whether there is nothing else to do. */
  over?: (spot: Spot) => boolean;
  /** What is being moved, once it lands. */
  part: () => Node | null;
  cancelled?: () => void;
}

function follow(event: PointerEvent, { label, over, part, cancelled }: Handlers) {
  if (event.button !== 0) return;
  const start = views.of(event.currentTarget as Element);
  const page = start.window;
  const controller = new AbortController();
  const { signal } = controller;
  let started = false;
  let handled = false;
  let asking: Promise<void> | null = null;
  let hovered: { id: string; timer: ReturnType<typeof setTimeout> } | null = null;

  /** Opens the tab that the pointer rests on, to drop inside of it. */
  function hover(id: string | undefined) {
    if (hovered?.id === id) return;
    clearTimeout(hovered?.timer);
    hovered = id
      ? { id, timer: setTimeout(() => (app.activeId = id), OPEN_TAB_MS) }
      : null;
  }

  function at(spot: Spot) {
    handled = over?.(spot) ?? false;
    const tab = spot.view.window.document
      .elementFromPoint(spot.x, spot.y)
      ?.closest<HTMLElement>("[data-tab]");
    hover(handled ? undefined : tab?.dataset.tab);
    const landing = handled ? null : landingAt(spot);
    panelDrag.current = { label, ...spot, landing, outside: false };
  }

  /** Asks the system what is under the pointer, one question at a time. */
  function ask(): Promise<void> {
    asking ??= findSpot()
      .catch(() => null)
      .then((spot) => {
        asking = null;
        if (!panelDrag.current) return;
        if (spot) return at(spot);
        handled = false;
        hover(undefined);
        Object.assign(panelDrag.current, { landing: null, outside: true });
      });
    return asking;
  }

  function stop() {
    controller.abort();
    hover(undefined);
    const last = panelDrag.current;
    panelDrag.current = null;
    if (!started) return last;
    // Letting go is not a click on what was being dragged.
    const swallow = (click: MouseEvent) => {
      click.preventDefault();
      click.stopPropagation();
    };
    page.addEventListener("click", swallow, { capture: true });
    setTimeout(() => page.removeEventListener("click", swallow, { capture: true }));
    return last;
  }

  function cancel() {
    stop();
    if (started) cancelled?.();
  }

  page.addEventListener(
    "pointermove",
    ({ clientX: x, clientY: y, buttons }) => {
      if (!started && Math.hypot(x - event.clientX, y - event.clientY) <= THRESHOLD_PX) return;
      if (buttons === 0) return cancel();
      const spot = { view: start, x, y };
      if (!started) at(spot);
      started = true;
      if (isInside(spot)) at(spot);
      else void ask();
    },
    { signal },
  );
  page.addEventListener(
    "pointerup",
    async ({ clientX: x, clientY: y }) => {
      if (started && !isInside({ view: start, x, y })) {
        // An answer on its way is about an earlier place.
        await asking;
        await ask();
      }
      const last = stop();
      if (!started || !last || handled) return;
      const moved = part();
      if (!moved) return;
      if (last.outside) detach(moved);
      else if (last.landing) move(moved, last.landing.area, last.landing.target);
    },
    { signal, once: true },
  );
  page.addEventListener("pointercancel", cancel, { signal });
  page.addEventListener("keydown", (key) => key.key === "Escape" && cancel(), { signal });
}

export function dragPanel(event: PointerEvent, panel: Panel, label: string) {
  follow(event, { label, part: () => group([panel.id]) });
}

/** Moves a tab along the others, or everything in it somewhere else. */
export function dragTab(event: PointerEvent, tab: Tab, label: string) {
  const before = app.tabs;
  follow(event, {
    label,
    over({ view, x, y }) {
      const strip = view.window.document.elementFromPoint(x, y)?.closest("[data-tabs]");
      if (!strip) return false;
      const middles = [...strip.querySelectorAll<HTMLElement>("[data-tab]")]
        .filter((element) => element.dataset.tab !== tab.id)
        .map((element) => element.offsetLeft + element.offsetWidth / 2);
      const place = x - strip.getBoundingClientRect().left + (strip as HTMLElement).offsetLeft;
      app.placeTab(tab, middles.filter((middle) => middle < place).length);
      return true;
    },
    part: () =>
      tab instanceof SessionTab && panelsOf(tab.area.root).length > 0 ? tab.area.root : null,
    cancelled: () => app.restoreOrder(before),
  });
}
