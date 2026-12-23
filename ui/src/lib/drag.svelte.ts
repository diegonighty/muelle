import { api } from "./api";
import { reportError } from "./dialogs.svelte";
import { panelOf, systemWebview } from "./dock.svelte";
import type { Panel } from "./panels.svelte";
import { baseName } from "./paths";
import { type Source, app, transfer } from "./state.svelte";
import { type View, views } from "./views.svelte";

/** Movement that turns a click into a drag. */
export const THRESHOLD_PX = 5;
/** Time between checks of where the pointer is. */
const POINTER_CHECK_MS = 60;

interface Drag {
  sources: Source[];
  /** Panel the files come from. `null` for files from other programs. */
  from: Panel | null;
  /** Panel under the pointer that accepts them. */
  over: Panel | null;
  /** Window under the pointer, and the place in it. */
  view: View;
  x: number;
  y: number;
}

/** How the last drag ended, which decides how its image leaves. */
export type Ending = "dropped" | "cancelled" | "left";

export const drag = $state<{ current: Drag | null; ending: Ending }>({
  current: null,
  ending: "cancelled",
});

export interface Spot {
  view: View;
  x: number;
  y: number;
}

export const isInside = ({ view, x, y }: Spot) =>
  x >= 0 && y >= 0 && x < view.window.innerWidth && y < view.window.innerHeight;

/** Finds the window under a pointer that left the one where it was pressed. */
export async function findSpot(): Promise<Spot | null> {
  const found = await api.windowAtPointer();
  const view = found && views.named(found.label);
  return view ? { view, x: found.x, y: found.y } : null;
}

function panelAt({ view, x, y }: Spot, from: Panel | null): Panel | null {
  const element = view.window.document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-files]");
  const panel = panelOf(element?.dataset.files ?? "");
  // Files go from this computer to a server or back, never between servers.
  return panel && panel.kind !== (from?.kind ?? "local") ? panel : null;
}

function drop() {
  const { current } = drag;
  drag.ending = current?.over ? "dropped" : "cancelled";
  drag.current = null;
  if (current?.over) void transfer(current.from, current.over, current.sources);
}

/**
 * Follows the pointer from a pressed row.
 *
 * HTML drag and drop is not available: the webview reserves it for files coming
 * from other programs. Outside of the windows of Muelle, the system takes over.
 */
export function beginDrag(event: PointerEvent, from: Panel, sources: () => Source[]) {
  const start = views.of(event.currentTarget as Element);
  const page = start.window;
  const controller = new AbortController();
  const { signal } = controller;
  let items: Source[] = [];
  /** Whether the system is in charge of the drag. */
  let outside = false;
  /** Whether the system is being asked where the pointer is. */
  let asking = false;

  const end = (ending: Ending) => {
    controller.abort();
    drag.ending = ending;
    drag.current = null;
  };
  const show = (spot: Spot) => {
    const over = panelAt(spot, from);
    if (drag.current) Object.assign(drag.current, { ...spot, over });
    else drag.current = { sources: items, from, over, ...spot };
  };

  // The webview does not say when another window is in front, nor when the
  // pointer leaves for a second time, so ask the system.
  const watch = page.setInterval(() => {
    if (!app.dragOut || !drag.current || drag.current.view !== start) return;
    api.hasPointer(start.label).then(
      (here) => !here && drag.current && !signal.aborted && void cross(),
      () => {},
    );
  }, POINTER_CHECK_MS);
  signal.addEventListener("abort", () => page.clearInterval(watch));

  /** Goes on in another window of Muelle, or leaves for another program. */
  async function cross() {
    if (outside || asking) return;
    asking = true;
    const spot = await findSpot().catch(() => null);
    asking = false;
    if (signal.aborted || !drag.current) return;
    if (spot) show(spot);
    else await leave();
  }

  async function leave() {
    if (outside) return;
    const place = from.kind === "local" ? null : from.tab.session;
    if (!app.dragOut || (from.kind === "remote" && !place)) return end("cancelled");
    outside = true;
    drag.ending = "left";
    drag.current = null;
    try {
      const result = await api.dragOut(
        start.label,
        place,
        items.map((item) => item.path),
      );
      // Back in the window with the button still pressed: go on from here.
      if (result !== "returned") end("left");
    } catch (error) {
      end("left");
      reportError(error);
    } finally {
      outside = false;
    }
  }

  page.addEventListener(
    "pointermove",
    ({ clientX: x, clientY: y, buttons }) => {
      if (outside) return;
      if (items.length === 0) {
        if (Math.hypot(x - event.clientX, y - event.clientY) <= THRESHOLD_PX) return;
        items = sources();
        if (items.length === 0) return end("cancelled");
      }
      // The button was released where the window could not see it.
      if (buttons === 0) return end("cancelled");
      const spot = { view: start, x, y };
      if (drag.current && !isInside(spot)) void cross();
      else show(spot);
    },
    { signal },
  );
  page.addEventListener(
    "pointerup",
    () => {
      if (outside) return;
      controller.abort();
      drop();
    },
    { signal },
  );
  page.addEventListener("pointercancel", () => !outside && end("cancelled"), { signal });
  page.addEventListener(
    "blur",
    () => {
      if (outside) return;
      // Switching to another program with the files in hand.
      if (drag.current) void cross();
      else end("cancelled");
    },
    { signal },
  );
  page.addEventListener(
    "keydown",
    (key) => {
      if (key.key === "Escape") end("cancelled");
    },
    { signal },
  );
}

/** Accepts files dragged from other programs to a window. */
export function listenForExternalFiles(view: View) {
  return systemWebview(view).onDragDropEvent(({ payload }) => {
    if (payload.type === "leave") {
      drag.current = null;
      return;
    }
    const spot = {
      view,
      x: payload.position.x / view.window.devicePixelRatio,
      y: payload.position.y / view.window.devicePixelRatio,
    };
    const over = panelAt(spot, null);
    if (payload.type === "enter") {
      const sources = payload.paths.map((path) => ({ path, name: baseName(path) }));
      drag.current = { sources, from: null, over, ...spot };
    }
    if (drag.current) Object.assign(drag.current, { ...spot, over });
    if (payload.type === "drop") drop();
  });
}
