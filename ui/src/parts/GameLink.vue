<script setup lang="ts">
import type { OfferKind } from "../contract/contract";
import { gameHref } from "../router";

/** Le titre d'un jeu. Son lien couvre toute la carte (`.card`) ; les boutons de la carte passent au-dessus. */
defineProps<{ id: string; title: string; kind?: OfferKind }>();
</script>

<template>
  <template v-if="kind === 'mystery'">{{ title }}</template>
  <a v-else :href="gameHref(id)">{{ title }}</a>
</template>

<style scoped>
a { text-decoration: none; }
a::after { content: ""; position: absolute; inset: -0.4rem; border-radius: 12px; }
a:focus-visible { outline: none; }
a:focus-visible::after { outline: 2px solid var(--accent); }
</style>
