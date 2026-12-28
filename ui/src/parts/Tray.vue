<script setup lang="ts">
import head from "../assets/tete.webp";
import { t } from "../i18n";
import { clock } from "../lib/time";

const evening = new Date(2026, 0, 1, 18).toISOString();
</script>

<!-- Schéma de la barre des tâches : la flèche ouvre les icônes cachées, razzia est dedans. -->
<template>
  <svg viewBox="0 0 400 260" role="img" :aria-label="t('tour.tray.picture')">
    <rect class="screen" x="1" y="1" width="398" height="258" rx="18" />
    <path class="bar" d="M1 204h398v37a18 18 0 0 1-18 18H19a18 18 0 0 1-18-18z" />
    <rect class="panel" x="110" y="78" width="148" height="104" rx="12" />
    <rect v-for="[x, y] in [[126, 94], [168, 94], [210, 94], [126, 136], [210, 136]]" :key="`${x}-${y}`" class="app" :x="x" :y="y" width="32" height="32" rx="7" />
    <image :href="head" x="164" y="132" width="40" height="40" />
    <rect class="ring" x="160" y="128" width="48" height="48" rx="12" />
    <rect class="key" x="166" y="213" width="36" height="36" rx="8" />
    <path class="arrow" d="M176 235l8-8 8 8" />
    <path class="glyph" d="M222 233a12 12 0 0 1 18 0M226 237.500a6 6 0 0 1 10 0M258 227h5l6-5v18l-6-5h-5z" />
    <text x="382" y="236" text-anchor="end">{{ clock(evening) }}</text>
  </svg>
</template>

<style scoped>
svg { direction: ltr; display: block; width: 100%; height: auto; }
.screen { fill: var(--cover-0); stroke: var(--line); stroke-width: 2; }
.bar { fill: var(--side); }
.panel { fill: var(--side); stroke: var(--lift-2); stroke-width: 2; }
.app { fill: var(--lift-2); }
.ring, .arrow { fill: none; stroke: var(--accent); stroke-width: 3; stroke-linecap: round; stroke-linejoin: round; }
.key { fill: var(--lift-2); }
.glyph { fill: none; stroke: var(--dim); stroke-width: 2.500; stroke-linecap: round; stroke-linejoin: round; }
text { fill: var(--text); font-size: 17px; }
</style>
