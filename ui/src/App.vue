<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { setLanguage } from "./i18n";
import HiddenNote from "./parts/HiddenNote.vue";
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

// The first screen waits for its language; on a change, the old one stays until the new one arrives.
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
/** To the start of the screen: under the side panel when the window is too narrow to put them side by side. */
function toTop(screen: HTMLElement | undefined): void {
  if (page.value && screen) page.value.scrollTo(0, page.value.scrollTop + screen.getBoundingClientRect().top - page.value.getBoundingClientRect().top);
}
const main = ref<HTMLElement>();
watch(route, async (name) => {
  app.problem = null;
  app.tour = false;
  if (name === "history") void loadHistory();
  await nextTick();
  toTop(main.value);
  main.value?.focus({ preventScroll: true });
});

// A game page opens on top of the screen, which keeps its place and scroll position.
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
    toTop(sheet.value);
    sheet.value?.focus({ preventScroll: true });
  } else if (before && origin === route.value) {
    page.value?.scrollTo(0, kept);
    document.querySelector<HTMLElement>(`[data-game="${CSS.escape(before)}"] a`)?.focus({ preventScroll: true });
  }
});
</script>

<template>
  <TitleBar />
  <Problem />
  <div ref="page" class="page">
    <Opening v-if="!snapshot || !spoken" />
    <Tutorial v-else-if="!snapshot.settings.onboarding_done || app.tour" :snapshot="snapshot" />
    <div v-else class="split">
      <SidePanel :snapshot="snapshot" />
      <main v-if="game" ref="sheet" class="stage sheet" tabindex="-1">
        <Game :id="game" :key="game" :snapshot="snapshot" />
      </main>
      <main v-show="!game" ref="main" class="stage" tabindex="-1">
        <Home v-if="route === 'home'" :snapshot="snapshot" />
        <History v-else-if="route === 'history'" />
        <Accounts v-else-if="route === 'accounts'" :snapshot="snapshot" />
        <Settings v-else :snapshot="snapshot" />
      </main>
      <HiddenNote />
    </div>
  </div>
</template>
