<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { followFocus } from "../lib/focus";
import { apiErrorText } from "../lib/text";
import Scene from "../parts/Scene.vue";
import Icon from "../lib/Icon.vue";
import Problem from "../parts/Problem.vue";
import { app, findRescue, installUpdate, load } from "../store";

const error = computed(() => app.loadError && apiErrorText(app.loadError));
const version = computed(() => (typeof app.rescue === "object" ? app.rescue?.version : undefined));
// Aucun état n'arrive ici : l'appel en cours dit seul où en est le téléchargement.
const running = computed(() => app.pending.has("update:install"));
</script>

<template>
  <div class="split">
    <div class="side" />
    <main v-if="error" class="stage" tabindex="-1">
      <Problem />
      <div>
        <Scene class="big" place="ile" pose="desole" />
        <div role="alert">
          <h1 class="screen-title">{{ error.what }}</h1>
          <p class="prose todo">{{ error.todo }}</p>
        </div>
        <p class="news" role="status">
          <template v-if="version">{{ t(running ? "update.downloading" : "update.available", { version }) }}</template>
          <template v-else-if="app.rescue === 'offline'">{{ t("sentence", { text: t("error.offline.what") }) }}</template>
        </p>
        <div class="buttons">
          <button v-if="version" class="go" type="button" :aria-disabled="running" @click="running || installUpdate()">
            <Icon v-if="running" name="spin" />{{ t("button.update") }}
          </button>
          <button v-else-if="app.rescue === 'offline'" class="go" type="button" @click="followFocus(findRescue)">{{ t("update.search") }}</button>
          <button :class="app.rescue ? 'quiet' : 'go'" type="button" :aria-disabled="running" @click="running || followFocus(load)">{{ t("button.retry") }}</button>
        </div>
      </div>
    </main>
    <main v-else class="stage ghosts" tabindex="-1" aria-busy="true">
      <p class="sr" role="status">{{ t("opening") }}</p>
      <div aria-hidden="true"><i /><i /><i /></div>
    </main>
  </div>
</template>

<style scoped>
.todo { margin-top: 0.7rem; }
.news:not(:empty) { margin-top: 1.1rem; font-weight: 600; }
.buttons { display: flex; flex-wrap: wrap; gap: 0.6rem; margin-top: 1.4rem; }
/* N'apparaît que si le chargement dure : pas d'éclair au lancement. */
.ghosts div { display: grid; grid-template-columns: repeat(3, minmax(0, 22rem)); gap: clamp(1rem, 1.6vw, 2rem); animation: appear 0.2s 0.25s ease-out backwards; }
.ghosts i { aspect-ratio: 3 / 4; border-radius: 10px; background: var(--cover-0); }
@keyframes appear { from { opacity: 0; } }
</style>
