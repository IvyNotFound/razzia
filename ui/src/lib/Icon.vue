<script setup lang="ts">
const PATHS = {
  check: "M3.5 8.5l3 3 6-7",
  clock: "M8 2.2a5.8 5.8 0 1 0 0 11.6A5.8 5.8 0 0 0 8 2.2zM8 5v3.2l2 1.4",
  refresh: "M13.2 8A5.2 5.2 0 1 1 11.4 4M11.6 1.6V4.4H8.8",
  spin: "M8 2.4A5.6 5.6 0 1 1 2.4 8",
  open: "M9.2 3h3.8v3.8M13 3L7.6 8.4M11 9.6V13H3V5h3.4",
  alert: "M8 2.4L14.2 13H1.8zM8 6.4v3M8 11.1v.2",
  pause: "M5.6 3.4v9.2M10.4 3.4v9.2",
  play: "M5 3.2v9.6L12.6 8z",
  globe: "M8 2.2a5.8 5.8 0 1 0 0 11.6A5.8 5.8 0 0 0 8 2.2zM2.2 8h11.6M8 2.2c-4 3.600-4 8 0 11.6M8 2.2c4 3.600 4 8 0 11.6",
  back: "M9.8 3.4L5.2 8l4.6 4.6",
  down: "M4.4 6.4L8 10l3.6-3.6",
  close: "M4 4l8 8M12 4l-8 8",
} as const;
defineProps<{ name: keyof typeof PATHS }>();
</script>

<template>
  <svg class="icon" :class="{ spin: name === 'spin' }" viewBox="0 0 16 16" aria-hidden="true">
    <path :d="PATHS[name]" />
  </svg>
</template>

<style scoped>
.icon {
  flex: none;
  width: 1.15em;
  height: 1.15em;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.spin { animation: turn 0.9s steps(24) infinite; }
@keyframes turn { to { rotate: 360deg; } }
</style>
