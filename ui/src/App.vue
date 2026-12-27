<script setup lang="ts">
import { watchEffect } from "vue";
import DirectionA from "./maquettes/DirectionA.vue";
import DirectionB from "./maquettes/DirectionB.vue";
import { mock } from "./maquettes/state";

const bare = new URLSearchParams(location.search).has("bare");
watchEffect(() => {
  document.documentElement.dataset.direction = mock.direction;
});
function reset(): void {
  mock.done = [];
}
</script>

<template>
  <DirectionA v-if="mock.direction === 'a'" />
  <DirectionB v-else />
  <form v-if="!bare" class="switcher" aria-label="Sélecteur de maquette" @submit.prevent>
    <label>Direction <select v-model="mock.direction"><option value="a">A</option><option value="b">B</option></select></label>
    <label>État <select v-model="mock.state" @change="reset"><option>active</option><option>action_required</option></select></label>
    <label><input v-model="mock.covers" type="checkbox" /> Jaquettes fictives</label>
  </form>
</template>

<style scoped>
.switcher {
  position: fixed; right: 12px; bottom: 12px; z-index: 10; display: flex; gap: 14px; align-items: center;
  padding: 8px 12px; border: 1px dashed #777; border-radius: 6px; background: #000; color: #ddd;
  font: 12px/1.4 "Segoe UI", sans-serif;
}
.switcher select { background: #222; border: 1px solid #555; border-radius: 3px; }
</style>
