// Movement shared by the whole interface.
//
// Only transforms and opacity are animated: the graphics card draws them alone,
// so nothing has to be measured again and the terminal keeps its size.
import { tick } from "svelte";
import { cubicOut } from "svelte/easing";
import type { TransitionConfig } from "svelte/transition";

/** Same curve as `--ease` in app.css. */
const EASE = "cubic-bezier(0.22, 1, 0.36, 1)";
const FOLDER_MS = 200;
const FOLDER_PX = 22;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

/** A duration, or zero if the user asked the system for less movement. */
export const ms = (duration: number) => (reduced.matches ? 0 : duration);

/**
 * Changes the arrangement of the window, sliding every named pane from its old
 * place to the new one. The change itself happens at once.
 */
export function morph(update: () => void) {
  if (reduced.matches || document.hidden || !document.startViewTransition) return update();
  const transition = document.startViewTransition(async () => {
    update();
    await tick();
  });
  // A quicker second change skips the movement of the first one.
  transition.ready.catch(() => {});
}

/** Slides a new folder in: from the right when going deeper, from the left when going back. */
export function slideFolder(element: HTMLElement, depth: number) {
  if (reduced.matches) return;
  element.animate(
    [
      { opacity: 0, transform: `translateX(${Math.sign(depth) * FOLDER_PX}px)` },
      { opacity: 1, transform: "none" },
    ],
    { duration: FOLDER_MS, easing: EASE },
  );
}

/** Keeps an element on the page while CSS plays its exit. */
export function linger(_: Element, { duration }: { duration: number }): TransitionConfig {
  return { duration: ms(duration) };
}

/** Appears growing slightly, and leaves the same way. */
export function pop(_: Element, { duration = 160 } = {}): TransitionConfig {
  return {
    duration: ms(duration),
    easing: cubicOut,
    css: (t) => `opacity: ${t}; transform: scale(${0.94 + 0.06 * t})`,
  };
}

/**
 * Tells CSS where the pressed button of a group is, so that its background can
 * slide from one to another.
 */
export function slidingPill(group: HTMLElement) {
  const place = () => {
    const pressed = group.querySelector<HTMLElement>('[aria-pressed="true"]');
    group.classList.toggle("pill", pressed !== null);
    if (!pressed) return;
    group.style.setProperty("--pill-x", `${pressed.offsetLeft}px`);
    group.style.setProperty("--pill-width", `${pressed.offsetWidth}px`);
  };
  place();
  // The first position is not a movement.
  const frame = requestAnimationFrame(() => group.classList.add("moving"));
  const presses = new MutationObserver(place);
  presses.observe(group, { attributeFilter: ["aria-pressed"], subtree: true });
  const sizes = new ResizeObserver(place);
  sizes.observe(group);
  return () => {
    cancelAnimationFrame(frame);
    presses.disconnect();
    sizes.disconnect();
  };
}
