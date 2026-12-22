import { getCurrentWebview } from "@tauri-apps/api/webview";
import { baseName } from "./paths";
import { SessionTab, type Side, type Source, app, transfer } from "./state.svelte";

/** Movement that turns a click into a drag. */
const THRESHOLD_PX = 5;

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

export const drag = $state<{ current: Drag | null }>({ current: null });

function paneAt(x: number, y: number, from: Side): Side | null {
  const pane = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-pane]");
  const side = pane?.dataset.pane as Side | undefined;
  return side && side !== from ? side : null;
}

function drop(tab: SessionTab) {
  const { current } = drag;
  drag.current = null;
  if (current?.over) {
    void transfer(tab, current.over === "remote" ? "upload" : "download", current.sources);
  }
}

/**
 * Follows the pointer from a pressed row.
 *
 * HTML drag and drop is not available: the webview reserves it for files coming
 * from other programs.
 */
export function beginDrag(
  event: PointerEvent,
  tab: SessionTab,
  from: Side,
  sources: () => Source[],
) {
  const controller = new AbortController();
  const { signal } = controller;
  const finish = () => {
    controller.abort();
    drag.current = null;
  };
  addEventListener(
    "pointermove",
    ({ clientX: x, clientY: y }) => {
      if (drag.current) {
        Object.assign(drag.current, { x, y, over: paneAt(x, y, from) });
      } else if (Math.hypot(x - event.clientX, y - event.clientY) > THRESHOLD_PX) {
        const items = sources();
        if (items.length === 0) return finish();
        drag.current = { sources: items, from, over: null, x, y, external: false };
      }
    },
    { signal },
  );
  addEventListener(
    "pointerup",
    () => {
      controller.abort();
      drop(tab);
    },
    { signal },
  );
  addEventListener("pointercancel", finish, { signal });
  addEventListener("blur", finish, { signal });
  addEventListener(
    "keydown",
    (key) => {
      if (key.key === "Escape") finish();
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
