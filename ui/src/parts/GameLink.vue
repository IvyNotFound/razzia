<script setup lang="ts">
import type { OfferKind } from "../contract/contract";
import { gameHref } from "../router";

/** A game's title. `store`: the store, when only its logo shows it. The link covers the whole card (`.card`); the card's buttons sit above it. */
defineProps<{ id: string; title: string; kind?: OfferKind; store?: string }>();
</script>

<template>
  <template v-if="kind === 'mystery'">{{ title }}</template>
  <a v-else :href="gameHref(id)" :title="store && `${title} · ${store}`">{{ title }}<span v-if="store" class="sr">{{ `, ${store}` }}</span></a>
</template>

<style scoped>
a { text-decoration: none; }
a::after { content: ""; position: absolute; inset: -0.4rem; border-radius: 12px; }
a:focus-visible { outline: none; }
a:focus-visible::after { outline: 2px solid var(--accent); }
</style>
