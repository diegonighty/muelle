import type { Area } from "./panels.svelte";

/** Label of the main window. */
export const MAIN = "main";

/**
 * A window of Muelle. The page of the main one draws in all of them, so they
 * share everything, but each has its own document.
 */
export class View {
  constructor(
    readonly label: string,
    readonly window: Window,
    /** What it shows. The main window shows its tabs instead. */
    readonly area: Area | null,
  ) {
    // The last window in use is where questions are asked.
    for (const event of ["focus", "pointerdown", "keydown"]) {
      window.addEventListener(event, () => (views.current = this), { capture: true });
    }
  }
}

class Views {
  all = $state.raw<View[]>([]);
  current = $state.raw() as View;

  get main(): View {
    return this.all[0]!;
  }

  /** Has to be called before anything is drawn. */
  start() {
    this.current = new View(MAIN, window, null);
    this.all = [this.current];
  }

  add(view: View) {
    this.all = [...this.all, view];
    this.current = view;
  }

  remove(view: View) {
    this.all = this.all.filter((other) => other !== view);
    if (this.current === view) this.current = this.main;
  }

  named(label: string): View | undefined {
    return this.all.find((view) => view.label === label);
  }

  of(element: Element): View {
    const owner = element.ownerDocument.defaultView;
    return this.all.find((view) => view.window === owner) ?? this.main;
  }
}

export const views = new Views();
