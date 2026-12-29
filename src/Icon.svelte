<script lang="ts">
  interface Props {
    name: string;
    size?: number;
  }

  let { name, size = 18 }: Props = $props();
  const paths: Record<string, string> = {
    clock: "M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18ZM12 7v5l4 2",
    stats: "M3 20h18M5 16v-4M12 16V4M19 16V8",
    settings:
      "M3 7h4m4 0h10M3 17h10m4 0h4M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
    mini: "M10 19H3V5h18v5M13 13h8v6h-8z",
    plus: "M5 12h14M12 5v14",
    back: "M15 5l-7 7 7 7",
    next: "M9 5l7 7-7 7",
    down: "M5 9l7 7 7-7",
    up: "M5 15l7-7 7 7",
    play: "M7 4l12 8-12 8z",
    pause: "M8 5v14M16 5v14",
    stop: "M5 5h14v14H5z",
    close: "M6 6l12 12M6 18L18 6",
    warning: "M12 3 2 20h20L12 3ZM12 10v4m0 3v.1",
    info: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM12 10v6m0-9v.1",
    check: "M4 12l5 5L20 6",
    edit: "M4 16l12-12 4 4L8 20H4zM14 6l4 4",
    archive: "M3 4h18v5H3zM5 9v11h14V9M10 13h4",
    eye: "M2.5 12c2.6-4.1 5.8-6.2 9.5-6.2s6.9 2.1 9.5 6.2c-2.6 4.1-5.8 6.2-9.5 6.2S5.1 16.1 2.5 12ZM12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6Z",
    pointer: "M5 3l15 10-7 1-3 7zM3 21L21 3",
    expand: "M4 10V4h6M14 20h6v-6M4 4l6 6m4 4 6 6",
    more: "M5 12h.2M12 12h.2M19 12h.2",
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  aria-hidden="true"
  fill="none"
  stroke="currentColor"
  stroke-width={name === "more" ? 3.3 : 1.8}
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <path d={paths[name]} />
</svg>
