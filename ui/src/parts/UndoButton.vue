<script setup lang="ts">
import type { OfferView } from "../contract/contract";
import { t } from "../i18n";
import { titleOf } from "../lib/text";
import { unmarkOwned } from "../store";

/** Revient sur « Je l'ai ajouté », tant que l'offre est encore là. */
defineProps<{ offer: OfferView }>();
</script>

<template>
  <button v-if="offer.declared" class="plain small" type="button" @click="unmarkOwned(offer.id)">
    {{ t("button.cancel") }}<span class="sr">{{ ` : ${t("button.owned")}, ${titleOf(offer)}` }}</span>
  </button>
</template>

<style scoped>
button { margin-inline-start: 0.2rem; padding: 0.1rem 0.4rem; text-decoration: underline; text-underline-offset: 0.2em; }
</style>
