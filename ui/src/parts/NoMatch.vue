<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import { t } from "../i18n";
import { emptied } from "../lib/filter";
import Scene, { type Place } from "./Scene.vue";

defineProps<{ place: Place }>();
onMounted(() => (emptied.value = true));
onUnmounted(() => (emptied.value = false));
</script>

<template>
  <div role="status">
    <Scene class="big" :place="place" pose="perdu" />
    <p class="screen-title">{{ t("filter.none.what") }}</p>
    <p class="dim">{{ t("filter.none.todo") }}</p>
  </div>
</template>

<style scoped>
.dim { margin-top: 0.6rem; }
</style>
