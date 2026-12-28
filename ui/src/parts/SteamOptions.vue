<script setup lang="ts">
import type { Settings } from "../contract/contract";
import { t } from "../i18n";

/** Les choix propres à Steam, les mêmes dans Réglages et dans le tutoriel. */
defineProps<{ draft: Settings }>();
defineEmits<{ save: [] }>();
</script>

<template>
  <div class="option" :class="{ asleep: draft.modes.steam === 'off' }">
    <div>
      <label for="dlc">{{ t("settings.dlc") }}</label>
      <p id="dlc-note" class="dim small">{{ t("settings.dlc.note") }}</p>
    </div>
    <input id="dlc" v-model="draft.include_dlc" type="checkbox" role="switch" :disabled="draft.modes.steam === 'off'" aria-describedby="dlc-note" @change="$emit('save')" />
  </div>
</template>

<style scoped>
.option { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
.asleep { opacity: 0.5; }
.asleep label, .asleep input { cursor: default; }
</style>
