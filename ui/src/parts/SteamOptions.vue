<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import type { Settings, StoreMode } from "../contract/contract";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import ModePicker from "./ModePicker.vue";

/** Les choix propres à Steam, les mêmes dans Réglages et dans le tutoriel. */
const props = defineProps<{ draft: Settings }>();
const emit = defineEmits<{ save: [] }>();

// L'ajout automatique enfreint les conditions de Steam : rien n'est enregistré avant un accord explicite.
const asking = ref(false);
const picker = ref<HTMLElement>();
const mode = computed({
  get: (): StoreMode => (asking.value ? "auto" : props.draft.modes.steam),
  set(wanted: StoreMode) {
    asking.value = wanted === "auto" && props.draft.modes.steam !== "auto";
    if (!asking.value) apply(wanted);
  },
});
function apply(wanted: StoreMode): void {
  if (wanted === props.draft.modes.steam) return;
  props.draft.modes.steam = wanted;
  emit("save");
}
async function answer(accepted: boolean): Promise<void> {
  asking.value = false;
  if (accepted) apply("auto");
  // Les deux boutons disparaissent : le clavier revient au choix.
  await nextTick();
  picker.value?.querySelector<HTMLElement>("input:checked")?.focus();
}
</script>

<template>
  <div ref="picker"><ModePicker v-model="mode" store="steam" aria-describedby="steam-terms" /></div>
  <div v-if="asking" class="wide ask" role="alert">
    <p id="steam-terms"><Icon name="alert" /><span>{{ t("steam.warning.text") }}</span></p>
    <button class="quiet" type="button" @click="answer(false)">{{ t("button.cancel") }}</button>
    <button class="quiet" type="button" @click="answer(true)">{{ t("steam.warning.accept") }}</button>
  </div>
  <p v-else-if="draft.modes.steam === 'auto'" id="steam-terms" class="wide dim small terms">{{ t("steam.warning.text") }}</p>
  <div class="wide option" :class="{ asleep: draft.modes.steam === 'off' }">
    <div>
      <label for="dlc">{{ t("settings.dlc") }}</label>
      <p id="dlc-note" class="dim small">{{ t("settings.dlc.note") }}<template v-if="draft.modes.steam === 'auto'">{{ ` ${t("settings.dlc.auto")}` }}</template></p>
    </div>
    <input id="dlc" v-model="draft.include_dlc" type="checkbox" role="switch" :disabled="draft.modes.steam === 'off'" aria-describedby="dlc-note" @change="$emit('save')" />
  </div>
</template>

<style scoped>
.wide { flex: 1 0 100%; box-sizing: border-box; padding-inline-start: var(--inset, 0); }
.option { display: flex; align-items: center; justify-content: space-between; gap: 1rem; padding-block: 0.5rem; }
.asleep { opacity: 0.5; }
.asleep label, .asleep input { cursor: default; }
.terms { margin-top: 0.3rem; text-wrap: pretty; }
.ask { display: flex; flex-wrap: wrap; gap: 0.6rem; margin-block: 0.5rem; padding: 0.9rem 1rem; border: 1px solid var(--edge); border-radius: 10px; }
.ask p { display: flex; flex: 1 0 100%; gap: 0.7rem; text-wrap: pretty; }
.ask .icon { margin-top: 0.17em; }
</style>
