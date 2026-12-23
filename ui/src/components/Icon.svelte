<script lang="ts" module>
  const PATHS = {
    folder: "M2 4.5h4l1.5 2H14v6.5H2z",
    file: "M4 2h5l3 3v9H4zM9 2v3h3",
    server: "M2.5 3h11v4h-11zM2.5 9h11v4h-11zM5 5h.01M5 11h.01",
    computer: "M2 3h12v8H2zM6 14h4M8 11v3",
    search: "M11.2 7a4.2 4.2 0 1 1-8.4 0 4.2 4.2 0 0 1 8.4 0M10.2 10.2l3.3 3.3",
    plus: "M8 3v10M3 8h10",
    close: "M4 4l8 8M12 4l-8 8",
    up: "M8 13V3M4 7l4-4 4 4",
    down: "M8 3v10M4 9l4 4 4-4",
    right: "M3 8h10M9 4l4 4-4 4",
    left: "M13 8H3M7 4 3 8l4 4",
    refresh: "M13 8a5 5 0 1 1-1.5-3.5M13 2.5v3h-3",
    terminal: "M2 3h12v10H2zM4.5 6l2 2-2 2M8.5 10h3",
    stacked: "M2 3h12v10H2zM2 8h12M8 8v5",
    side: "M2 3h12v10H2zM5 3v10M8 3v10M10 6.5 11.5 8 10 9.5",
    columns: "M2 3h12v10H2zM5.7 3v10M10.3 3v10M7.3 6.5 8.8 8 7.3 9.5",
    grid: "M2 3h12v10H2zM8 3v10M2 8h12",
    detach: "M7 3H3v10h10V9M9.5 3H13v3.5M13 3 7.5 8.5",
    dock: "M7 3H3v10h10V9M13 3 7.5 8.5M7.5 5v3.5H11",
    restore: "M3 6h7v7H3zM6 6V3h7v7h-3",
    pause: "M5.5 4v8M10.5 4v8",
    play: "M5 3.5v9l7-4.5z",
    check: "M3 8.5l3.2 3L13 4.5",
    warning: "M8 2.5 14 13H2zM8 6.5v3M8 11.2h.01",
    minimize: "M3 8h10",
    maximize: "M3.5 3.5h9v9h-9z",
    link: "M2 5h3v6H2M14 5h-3v6h3M5 8h6",
    folderPlus: "M2 4.5h4l1.5 2H14v6.5H2zM8 8.3v3M6.5 9.8h3",
    key: "M7.6 11a2.6 2.6 0 1 1-5.2 0 2.6 2.6 0 0 1 5.2 0M7 9l6-6M10.5 5.5l2 2",
    settings: "M2 4.5h7M12 4.5h2M2 11.5h2M7 11.5h7M9 3v3M12 3v3M4 10v3M7 10v3M9 3h3v3H9zM4 10h3v3H4z",
    edit: "M3 13l.6-2.8L10.5 3.3l2.2 2.2-6.9 6.9z",
  } as const;
  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props();
</script>

<svg viewBox="0 0 16 16" aria-hidden="true"><path d={PATHS[name]} /></svg>

<style>
  svg {
    flex: none;
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
