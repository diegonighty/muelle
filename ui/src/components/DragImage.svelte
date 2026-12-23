<script lang="ts">
  import { cubicIn, cubicOut } from "svelte/easing";
  import { Spring } from "svelte/motion";
  import type { TransitionConfig } from "svelte/transition";
  import { type Ending, drag } from "../lib/drag.svelte";
  import { tn } from "../lib/i18n.svelte";
  import { ms } from "../lib/motion";
  import type { Source } from "../lib/state.svelte";
  import type { View } from "../lib/views.svelte";

  let { view }: { view: View } = $props();

  const OFFSET = { x: 14, y: 10 };
  const LAND_MS = 160;
  const RETURN_MS = 240;

  // Follows the pointer closely, with just enough delay to feel like an object.
  const position = new Spring({ x: 0, y: 0 }, { stiffness: 0.42, damping: 0.86 });
  const visible = $derived(drag.current?.from != null && drag.current.view === view);
  // Kept after the drag, for as long as the image takes to leave.
  let shown = $state.raw<{ from: string; sources: Source[] }>({ from: "local", sources: [] });
  let origin = { x: 0, y: 0 };

  $effect(() => {
    const { current } = drag;
    if (!current?.from || current.view !== view) return;
    const target = { x: current.x + OFFSET.x, y: current.y + OFFSET.y };
    if (shown.sources !== current.sources) {
      shown = { from: current.from.kind, sources: current.sources };
      origin = target;
      void position.set(target, { instant: true });
    } else {
      void position.set(target, { instant: ms(1) === 0 });
    }
  });

  function lift(_: Element): TransitionConfig {
    return {
      duration: ms(140),
      easing: cubicOut,
      css: (t) => `opacity: ${t}; transform: scale(${0.8 + 0.2 * t})`,
    };
  }

  /** Sinks where it was dropped, or flies back to where it came from. */
  function leave(_: Element): TransitionConfig {
    const ending: Ending = drag.ending;
    if (ending === "left") return { duration: 0 };
    if (ending === "dropped") {
      return {
        duration: ms(LAND_MS),
        easing: cubicIn,
        css: (t) => `opacity: ${t}; transform: scale(${0.6 + 0.4 * t})`,
      };
    }
    const { x, y } = position.current;
    const [back, up] = [origin.x - x, origin.y - y];
    return {
      duration: ms(RETURN_MS),
      easing: cubicOut,
      css: (t, u) => `opacity: ${t}; transform: translate(${back * u}px, ${up * u}px)`,
    };
  }
</script>

{#if visible}
  <div
    class="follower"
    style:transform="translate({position.current.x}px, {position.current.y}px)"
  >
    <div class={["card", shown.from, { stack: shown.sources.length > 1 }]} in:lift|global out:leave|global>
      {shown.sources.length === 1
        ? shown.sources[0]?.name
        : tn("drop.items", shown.sources.length)}
    </div>
  </div>
{/if}

<style>
  .follower {
    position: fixed;
    z-index: 10;
    top: 0;
    left: 0;
    pointer-events: none;
    will-change: transform;
  }

  .card {
    max-width: 260px;
    overflow: hidden;
    padding: 6px 12px;
    border-radius: var(--radius);
    color: var(--on-accent);
    font-weight: 600;
    text-overflow: ellipsis;
    background: var(--card);
    white-space: nowrap;
  }

  .local {
    --card: var(--local);
  }

  .remote {
    --card: var(--remote);
  }

  /* More cards underneath. */
  .stack {
    box-shadow:
      3px 3px 0 -1px var(--ground),
      4px 4px 0 -1px color-mix(in srgb, var(--card) 60%, var(--ground)),
      7px 7px 0 -2px var(--ground),
      8px 8px 0 -2px color-mix(in srgb, var(--card) 35%, var(--ground));
  }
</style>
