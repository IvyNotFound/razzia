<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { LANGUAGES, matchLanguage } from "../i18n/list";
import Icon from "../lib/Icon.vue";

/** Étiquette BCP 47, `null` : celle de Windows. */
const model = defineModel<string | null>({ required: true });
const windows = LANGUAGES[matchLanguage(navigator.language)].name;
const chosen = computed({
  get: () => (model.value === null ? "" : matchLanguage(model.value)),
  set: (tag: string) => (model.value = tag || null),
});
</script>

<!-- Le globe se reconnaît quand on ne lit pas la langue affichée. -->
<template>
  <div class="language">
    <label for="language"><Icon name="globe" />{{ t("settings.language") }}</label>
    <select id="language" v-model="chosen">
      <option value="">{{ t("settings.language.windows", { language: windows }) }}</option>
      <option v-for="({ name }, tag) in LANGUAGES" :key="tag" :value="tag" :lang="tag">{{ name }}</option>
    </select>
  </div>
</template>

<style scoped>
.language { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1.4rem; }
label { display: inline-flex; align-items: center; gap: 0.5rem; }
</style>
