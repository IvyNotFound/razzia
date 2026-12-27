<script setup lang="ts">
import type { StoreId, StoreMode } from "../contract/contract";
import Icon from "../lib/Icon.vue";
import { MODES, STORES } from "../lib/text";

const model = defineModel<StoreMode>({ required: true });
defineProps<{ store: StoreId }>();
const values = Object.keys(MODES) as StoreMode[];
</script>

<template>
  <fieldset class="modes">
    <legend class="sr">Mode pour {{ STORES[store].name }}</legend>
    <label v-for="value in values" :key="value" :class="{ on: model === value }">
      <input v-model="model" class="sr" type="radio" :name="`mode-${store}`" :value="value" />
      <Icon v-if="model === value" name="check" />{{ MODES[value] }}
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
