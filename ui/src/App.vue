<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { setLanguage } from "./i18n";
import Problem from "./parts/Problem.vue";
import SidePanel from "./parts/SidePanel.vue";
import TitleBar from "./parts/TitleBar.vue";
import { game, route } from "./router";
import Accounts from "./screens/Accounts.vue";
import Game from "./screens/Game.vue";
import History from "./screens/History.vue";
import Home from "./screens/Home.vue";
import Tutorial from "./screens/Tutorial.vue";
import Opening from "./screens/Opening.vue";
import Settings from "./screens/Settings.vue";
import { app, loadHistory, snapshot } from "./store";

// Le premier écran attend sa langue ; un changement garde l'ancienne jusqu'à l'arrivée de la nouvelle.
const spoken = ref(false);
watch(
  () => snapshot.value?.settings.language,
  async (tag) => {
    if (tag === undefined) return;
    await setLanguage(tag);
    spoken.value = true;
  },
  { immediate: true },
);

const page = ref<HTMLElement>();
const main = ref<HTMLElement>();
watch(route, async (name) => {
  app.problem = null;
  app.tour = false;
  if (name === "historique") void loadHistory();
  await nextTick();
  page.value?.scrollTo(0, 0);
  main.value?.focus({ preventScroll: true });
});

// La fiche s'ouvre par-dessus l'écran, qui garde sa place et sa position de défilement.
const sheet = ref<HTMLElement>();
let kept = 0;
let origin = route.value;
watch(game, async (id, before) => {
  app.problem = null;
  if (id && !before) {
    kept = page.value?.scrollTop ?? 0;
    origin = route.value;
  }
  await nextTick();
  if (id) {
    page.value?.scrollTo(0, 0);
    sheet.value?.focus({ preventScroll: true });
  } else if (before && origin === route.value) {
    page.value?.scrollTo(0, kept);
    document.querySelector<HTMLElement>(`[data-game="${CSS.escape(before)}"] a`)?.focus({ preventScroll: true });
  }
});
</script>

<template>
  <TitleBar />
  <div ref="page" class="page">
    <Opening v-if="!snapshot || !spoken" />
    <Tutorial v-else-if="!snapshot.settings.onboarding_done || app.tour" :snapshot="snapshot" />
    <div v-else class="split">
      <SidePanel :snapshot="snapshot" />
      <main v-if="game" ref="sheet" class="stage sheet" tabindex="-1">
        <Game :id="game" :key="game" :snapshot="snapshot" />
      </main>
      <main v-show="!game" ref="main" class="stage" tabindex="-1">
        <Problem />
        <Home v-if="route === 'accueil'" :snapshot="snapshot" />
        <History v-else-if="route === 'historique'" />
        <Accounts v-else-if="route === 'comptes'" :snapshot="snapshot" />
        <Settings v-else :snapshot="snapshot" />
      </main>
    </div>
  </div>
</template>
