<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { panelDrag } from "../lib/panel-drag.svelte";
  import type { View } from "../lib/views.svelte";

  const OFFSET = { x: 14, y: 12 };

  let { view }: { view: View } = $props();
  const current = $derived(panelDrag.current?.view === view ? panelDrag.current : null);
  let width = $state(0);
  // On the other side of the pointer, when there is no space.
  const left = $derived.by(() => {
    if (!current) return 0;
    const right = current.x + OFFSET.x;
    return right + width > view.window.innerWidth ? current.x - OFFSET.x - width : right;
  });
</script>

{#if current}
  <div
    aria-hidden="true"
    {@attach (element) => void (width = element.offsetWidth)}
    style:transform="translate({left}px, {current.y + OFFSET.y}px)"
    class={{ outside: current.outside }}
  >
    {current.label}
  </div>
{/if}
{#if current?.outside}
  <p role="status">{t("panel.dropOutside")}</p>
{/if}

<style>
  div,
  p {
    position: fixed;
    z-index: 30;
    max-width: 280px;
    padding: 6px 12px;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--raised);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  div {
    top: 0;
    left: 0;
  }

  .outside {
    display: none;
  }

  p {
    top: 50%;
    left: 50%;
    max-width: 90vw;
    box-shadow: var(--shadow);
    transform: translate(-50%, -50%);
  }
</style>
