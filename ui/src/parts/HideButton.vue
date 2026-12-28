<script setup lang="ts">
import type { AppSnapshot, OfferView } from "../contract/contract";
import { t } from "../i18n";
import { focusAfter } from "../lib/focus";
import { canHide, titleOf } from "../lib/text";
import { closeGame, game } from "../router";
import { app, hideOffer } from "../store";

/** « Ne plus afficher », pour une offre qui attend quelqu'un ou qui a échoué. */
const props = defineProps<{ offer: OfferView; snapshot: AppSnapshot; row?: boolean }>();
async function hide(): Promise<void> {
  const { id } = props.offer;
  await focusAfter(id, async () => {
    const done = await hideOffer(id, titleOf(props.offer));
    if (done && game.value === id) closeGame();
    return done;
  });
}
</script>

<template>
  <button v-if="canHide(offer, snapshot)" :class="row ? 'plain own small' : 'plain'" type="button" :aria-disabled="app.pending.has(`hide:${offer.id}`)" @click="hide">
    {{ t("button.hide") }}<span v-if="row" class="sr">{{ ` : ${titleOf(offer)}` }}</span>
  </button>
</template>

<style scoped>
.own { white-space: nowrap; margin-block-start: 0.1rem; margin-inline-start: -0.4rem; padding: 0.15rem 0.4rem; text-decoration: underline; text-underline-offset: 0.2em; }
button + .own { margin-inline-start: 0.4rem; }
</style>
