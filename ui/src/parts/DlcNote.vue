<script setup lang="ts">
import type { BaseGame, OfferKind } from "../contract/contract";
import { t } from "../i18n";

/** « DLC de <jeu de base> », rien pour un jeu. Un DLC peut se suffire à lui-même : ne pas dire le contraire. */
defineProps<{ item: { kind: OfferKind; base_game: BaseGame | null } }>();
</script>

<template>
  <p v-if="item.kind === 'dlc'" class="dim small">{{ item.base_game ? t("dlc.of", { game: item.base_game.title }) : "DLC" }}</p>
</template>

<style scoped>
p { overflow-wrap: anywhere; }
</style>
