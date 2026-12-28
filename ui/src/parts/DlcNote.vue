<script setup lang="ts">
import type { BaseGame, OfferKind } from "../contract/contract";
import { t } from "../i18n";

/** « DLC · Pour <jeu de base> », rien pour un jeu. */
defineProps<{ item: { kind: OfferKind; base_game: BaseGame | null } }>();
</script>

<template>
  <p v-if="item.kind === 'dlc'" class="dim small">
    <span class="tag">DLC</span><template v-if="item.base_game">{{ ` ${t("dlc.for", { game: item.base_game.title })}` }}</template>
  </p>
</template>

<style scoped>
p { overflow-wrap: anywhere; }
.tag { padding: 0 0.35em; border: 1px solid var(--edge); border-radius: 4px; font-size: 0.86em; }
</style>
