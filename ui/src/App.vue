<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import Problem from "./parts/Problem.vue";
import SidePanel from "./parts/SidePanel.vue";
import { route } from "./router";
import Accounts from "./screens/Accounts.vue";
import History from "./screens/History.vue";
import Home from "./screens/Home.vue";
import Onboarding from "./screens/Onboarding.vue";
import Opening from "./screens/Opening.vue";
import Settings from "./screens/Settings.vue";
import { app, loadHistory, snapshot } from "./store";

const main = ref<HTMLElement>();
watch(route, async (name) => {
  app.problem = null;
  if (name === "historique") void loadHistory();
  await nextTick();
  scrollTo(0, 0);
  main.value?.focus({ preventScroll: true });
});
</script>

<template>
  <Opening v-if="!snapshot" />
  <Onboarding v-else-if="!snapshot.settings.onboarding_done" :snapshot="snapshot" />
  <div v-else class="split">
    <SidePanel :snapshot="snapshot" />
    <main ref="main" class="stage" tabindex="-1">
      <Problem />
      <Home v-if="route === 'accueil'" :snapshot="snapshot" />
      <History v-else-if="route === 'historique'" />
      <Accounts v-else-if="route === 'comptes'" :snapshot="snapshot" />
      <Settings v-else :snapshot="snapshot" />
    </main>
  </div>
</template>
