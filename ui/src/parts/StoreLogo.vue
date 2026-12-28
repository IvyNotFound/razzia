<script setup lang="ts">
import { LOGOS, type LogoId } from "../lib/logos";

/** Le logo d'une boutique, de la couleur du texte. `quiet` : son nom est déjà écrit à côté. */
defineProps<{ store: LogoId; quiet?: boolean }>();
</script>

<template>
  <span class="logo" :title="quiet ? undefined : LOGOS[store].name">
    <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="LOGOS[store].path" /></svg>
    <span v-if="!quiet" :class="LOGOS[store].symbol ? 'small' : 'sr'">{{ LOGOS[store].name }}</span>
  </span>
</template>

<style scoped>
.logo { display: inline-flex; align-items: center; gap: 0.5em; vertical-align: middle; }
svg { flex: none; width: var(--logo, 1.3rem); height: var(--logo, 1.3rem); fill: currentColor; }
</style>
