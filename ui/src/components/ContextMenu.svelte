<script lang="ts" module>
  export interface MenuItem {
    label: string;
    danger?: boolean;
    disabled?: boolean;
    run: () => void;
  }
</script>

<script lang="ts">
  let {
    x,
    y,
    items,
    onclose,
  }: { x: number; y: number; items: MenuItem[]; onclose: () => void } = $props();
  let menu = $state<HTMLElement>();
  let position = $state({ left: 0, top: 0 });

  $effect(() => {
    if (!menu) return;
    const page = menu.ownerDocument.defaultView ?? window;
    // Keep the whole menu inside the window.
    position = {
      left: Math.max(0, Math.min(x, page.innerWidth - menu.offsetWidth - 4)),
      top: Math.max(0, Math.min(y, page.innerHeight - menu.offsetHeight - 4)),
    };
    buttons()[0]?.focus();
    const press = (event: PointerEvent) => !menu?.contains(event.target as Node) && onclose();
    page.addEventListener("pointerdown", press);
    page.addEventListener("blur", onclose);
    return () => {
      page.removeEventListener("pointerdown", press);
      page.removeEventListener("blur", onclose);
    };
  });

  const buttons = () => [
    ...(menu?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []),
  ];

  function navigate(event: KeyboardEvent) {
    event.stopPropagation();
    const all = buttons();
    const index = all.indexOf(menu?.ownerDocument.activeElement as HTMLButtonElement);
    if (event.key === "Escape" || event.key === "Tab") onclose();
    else if (event.key === "ArrowDown") all[(index + 1) % all.length]?.focus();
    else if (event.key === "ArrowUp") all.at(index - 1)?.focus();
    else return;
    event.preventDefault();
  }
</script>

<div
  bind:this={menu}
  role="menu"
  tabindex="-1"
  style:left="{position.left}px"
  style:top="{position.top}px"
  onkeydown={navigate}
>
  {#each items as item (item.label)}
    <button
      role="menuitem"
      class={{ danger: item.danger }}
      disabled={item.disabled}
      onclick={() => {
        onclose();
        item.run();
      }}>{item.label}</button
    >
  {/each}
</div>

<style>
  div {
    position: fixed;
    z-index: 20;
    display: grid;
    min-width: 170px;
    padding: 4px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--field);
    box-shadow: var(--shadow);
    transform-origin: 0 0;
    animation: pop 140ms var(--ease);
  }

  button {
    justify-content: flex-start;
    padding: 6px 10px;
  }

  .danger {
    color: var(--danger);
  }
</style>
