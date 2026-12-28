<script setup lang="ts">
import { computed, useId } from "vue";
import type { AppSnapshot } from "../contract/contract";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { app, installUpdate } from "../store";

/** `announce`: only one of the two notices speaks to the screen reader. */
const props = defineProps<{ snapshot: AppSnapshot; announce?: boolean }>();
const id = useId();

const update = computed(() => props.snapshot.update);
const running = computed(() => app.pending.has("update:install") || ["downloading", "installing"].includes(update.value?.stage ?? ""));
/** The cases where `install_update` would answer `busy`. */
const waiting = computed(
  () =>
    !running.value &&
    (["checking", "claiming"].includes(props.snapshot.phase) || update.value?.stage === "searching" || props.snapshot.accounts.some((account) => account.busy)),
);
const text = computed(() => {
  const version = update.value?.available;
  if (!version) return "";
  if (update.value?.stage === "installing") return t("update.installing");
  // “Razzia 1.1.0” reads as one block, even in an Arabic or Hebrew sentence.
  return t(running.value ? "update.downloading" : "update.available", { version }).replace(/Razzia (\u2068[^\u2069]*\u2069)/, "\u2066Razzia $1\u2069");
});
</script>

<template>
  <div v-if="update" class="update" :class="{ shown: text }">
    <div :id="id" :role="announce ? 'status' : undefined">
      <p v-if="text">{{ text }}</p>
      <p v-if="text && waiting" class="dim small">{{ t("update.wait") }}</p>
    </div>
    <button v-if="text" class="quiet" type="button" :aria-describedby="id" :aria-disabled="running || waiting" @click="running || waiting || installUpdate()">
      <Icon v-if="running" name="spin" />{{ t("button.update") }}
    </button>
  </div>
</template>

<style scoped>
.update.shown { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1.4rem; }
p { text-wrap: balance; }
</style>
