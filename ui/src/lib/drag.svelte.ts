import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./api";
import { reportError } from "./dialogs.svelte";
import { baseName } from "./paths";
import { SessionTab, type Side, type Source, app, transfer } from "./state.svelte";

/** Movement that turns a click into a drag. */
const THRESHOLD_PX = 5;
/** Time between checks of where the pointer is. */
const POINTER_CHECK_MS = 60;

interface Drag {
  sources: Source[];
  /** Pane the files come from. Files from other programs count as local. */
  from: Side;
  /** Pane under the pointer that accepts them. */
  over: Side | null;
  x: number;
  y: number;
  /** Other programs draw their own drag image. */
  external: boolean;
}

/** How the last drag ended, which decides how its image leaves. */
export type Ending = "dropped" | "cancelled" | "left";

export const drag = $state<{ current: Drag | null; ending: Ending }>({
  current: null,
  ending: "cancelled",
});

const isOutside = (x: number, y: number) => x < 0 || y < 0 || x >= innerWidth || y >= innerHeight;

function paneAt(x: number, y: number, from: Side): Side | null {
  const pane = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-pane]");
  const side = pane?.dataset.pane as Side | undefined;
  return side && side !== from ? side : null;
}

function drop(tab: SessionTab) {
  const { current } = drag;
  drag.ending = current?.over ? "dropped" : "cancelled";
  drag.current = null;
  if (current?.over) {
    void transfer(tab, current.over === "remote" ? "upload" : "download", current.sources);
  }
}

/**
 * Follows the pointer from a pressed row.
 *
 * HTML drag and drop is not available: the webview reserves it for files coming
 * from other programs. Outside of the window, the system takes over.
 */
export function beginDrag(
  event: PointerEvent,
  tab: SessionTab,
  from: Side,
  sources: () => Source[],
) {
  const controller = new AbortController();
  const { signal } = controller;
  let items: Source[] = [];
  /** Whether the system is in charge of the drag. */
  let outside = false;

  const end = (ending: Ending) => {
    controller.abort();
    drag.ending = ending;
    drag.current = null;
  };
  const show = (x: number, y: number) => {
    drag.current = { sources: items, from, over: paneAt(x, y, from), x, y, external: false };
  };

  // The webview does not say when another window is in front, nor when the
  // pointer leaves for a second time, so ask the system.
  const watch = setInterval(() => {
    if (!app.dragOut || !drag.current) return;
    api.hasPointer().then(
      (here) => !here && drag.current && !signal.aborted && void leave(),
      () => {},
    );
  }, POINTER_CHECK_MS);
  signal.addEventListener("abort", () => clearInterval(watch));

  async function leave() {
    if (outside) return;
    const place = from === "local" ? null : tab.session;
    if (!app.dragOut || (from === "remote" && !place)) return end("cancelled");
    outside = true;
    drag.ending = "left";
    drag.current = null;
    try {
      const result = await api.dragOut(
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

  addEventListener(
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
      if (drag.current && isOutside(x, y)) return void leave();
      if (drag.current) Object.assign(drag.current, { x, y, over: paneAt(x, y, from) });
      else show(x, y);
    },
    { signal },
  );
  addEventListener(
    "pointerup",
    () => {
      if (outside) return;
      controller.abort();
      drop(tab);
    },
    { signal },
  );
  addEventListener("pointercancel", () => !outside && end("cancelled"), { signal });
  addEventListener(
    "blur",
    () => {
      if (outside) return;
      // Switching to another program with the files in hand.
      if (drag.current) void leave();
      else end("cancelled");
    },
    { signal },
  );
  addEventListener(
    "keydown",
    (key) => {
      if (key.key === "Escape") end("cancelled");
    },
    { signal },
  );
}

/** Accepts files dragged from other programs. */
export function listenForExternalFiles() {
  return getCurrentWebview().onDragDropEvent(({ payload }) => {
    const tab = app.active;
    if (!(tab instanceof SessionTab) || payload.type === "leave") {
      drag.current = null;
      return;
    }
    const x = payload.position.x / devicePixelRatio;
    const y = payload.position.y / devicePixelRatio;
    if (payload.type === "enter") {
      const sources = payload.paths.map((path) => ({ path, name: baseName(path) }));
      drag.current = { sources, from: "local", over: null, x, y, external: true };
    }
    if (drag.current) Object.assign(drag.current, { x, y, over: paneAt(x, y, "local") });
    if (payload.type === "drop") drop(tab);
  });
}
