<script setup lang="ts">
import { t } from "../i18n";
</script>

<template>
  <p class="simulation small"><strong>{{ t("sentence", { text: t("simulation.title") }) }}</strong> {{ t("simulation.text") }}</p>
</template>

<style scoped>
.simulation { padding: 0.6rem 0.8rem; border: 1px dashed var(--edge); border-radius: 8px; text-wrap: pretty; }
strong { font-weight: 600; }
</style>
