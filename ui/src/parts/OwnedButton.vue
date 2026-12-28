<script setup lang="ts">
import { computed } from "vue";
import type { AppSnapshot, OfferView } from "../contract/contract";
import { t } from "../i18n";
import { canDeclare, STORES, titleOf } from "../lib/text";
import { app, markOwned } from "../store";

/** « Je l'ai ajouté ». Après une visite dans le logiciel de la boutique, un rappel le met en avant. */
const props = defineProps<{ offer: OfferView; snapshot: AppSnapshot; row?: boolean }>();
const visited = computed(() => app.visited.has(props.offer.id));
</script>

<template>
  <template v-if="canDeclare(offer, snapshot)">
    <p v-if="visited" class="small reminder" role="status">{{ t("task.client.reminder", { store: STORES[offer.store], owned: t("button.owned") }) }}</p>
    <button :class="visited ? 'quiet' : row ? 'plain own small' : 'plain'" type="button" @click="markOwned(offer.id)">
      {{ t("button.owned") }}<span v-if="row" class="sr">{{ ` : ${titleOf(offer)}` }}</span>
    </button>
  </template>
</template>

<style scoped>
.own { white-space: nowrap; margin-block-start: 0.1rem; margin-inline-start: -0.4rem; padding: 0.15rem 0.4rem; text-decoration: underline; text-underline-offset: 0.2em; }
.reminder { margin: 0.3rem 0 0.4rem; text-wrap: pretty; }
</style>
