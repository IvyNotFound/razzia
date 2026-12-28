<script setup lang="ts">
import type { StoreId, StoreMode } from "../contract/contract";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { modesFor, STORES } from "../lib/text";

const model = defineModel<StoreMode>({ required: true });
defineProps<{ store: StoreId }>();
</script>

<template>
  <fieldset class="modes">
    <legend class="sr">{{ t("mode.label", { store: STORES[store] }) }}</legend>
    <label v-for="value in modesFor(store)" :key="value" :class="{ on: model === value }">
      <input v-model="model" class="sr" type="radio" :name="`mode-${store}`" :value="value" />
      <Icon v-if="model === value" name="check" />{{ t(`mode.${value}`) }}
    </label>
  </fieldset>
</template>

<style scoped>
.modes { position: relative; display: inline-flex; flex-wrap: wrap; gap: 0.2rem; padding: 0.2rem; border-radius: 10px; background: var(--side); }
label { display: inline-flex; align-items: center; gap: 0.4rem; padding: 0.4rem 0.8rem; border-radius: 8px; color: var(--dim); white-space: nowrap; }
label:hover { color: var(--text); }
.on { background: var(--lift-2); color: var(--text); }
.on .icon { color: var(--accent); }
label:has(:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
