<script setup lang="ts">
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";

/** L'ajout automatique enfreint les conditions de Steam : un seul texte, partout où l'on peut l'activer. */
defineProps<{ accept: string }>();
defineEmits<{ answer: [accepted: boolean] }>();
</script>

<template>
  <div class="ask" role="alert">
    <p id="steam-terms"><Icon name="alert" /><span>{{ t("steam.warning.text") }}</span></p>
    <button class="quiet" type="button" @click="$emit('answer', false)">{{ t("button.cancel") }}</button>
    <button class="quiet" type="button" @click="$emit('answer', true)">{{ accept }}</button>
  </div>
</template>

<style scoped>
.ask { display: flex; flex-wrap: wrap; gap: 0.6rem; margin-block: 0.5rem; padding: 0.9rem 1rem; border: 1px solid var(--edge); border-radius: 10px; }
p { display: flex; flex: 1 0 100%; gap: 0.7rem; text-wrap: pretty; }
.icon { margin-top: 0.17em; }
</style>
