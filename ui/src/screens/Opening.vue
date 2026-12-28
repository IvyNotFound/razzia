<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { followFocus } from "../lib/focus";
import { apiErrorText } from "../lib/text";
import Mascot from "../parts/Mascot.vue";
import { app, load } from "../store";

const error = computed(() => app.loadError && apiErrorText(app.loadError));
</script>

<template>
  <div class="split">
    <header class="side"><p class="brand">razzia</p></header>
    <main v-if="error" class="stage" tabindex="-1" role="alert">
      <div>
        <Mascot class="big" pose="desole" />
        <h1 class="screen-title">{{ error.what }}</h1>
        <p class="prose todo">{{ error.todo }}</p>
        <button class="go" type="button" @click="followFocus(load)">{{ t("button.retry") }}</button>
      </div>
    </main>
    <main v-else class="stage ghosts" tabindex="-1" aria-busy="true">
      <p class="sr" role="status">{{ t("opening") }}</p>
      <div aria-hidden="true"><i /><i /><i /></div>
    </main>
  </div>
</template>

<style scoped>
.todo { margin: 0.7rem 0 1.4rem; }
/* N'apparaît que si le chargement dure : pas d'éclair au lancement. */
.ghosts div { display: grid; grid-template-columns: repeat(3, minmax(0, 22rem)); gap: clamp(1rem, 1.6vw, 2rem); animation: appear 0.2s 0.25s ease-out backwards; }
.ghosts i { aspect-ratio: 4 / 5; border-radius: 10px; background: var(--cover-0); }
@keyframes appear { from { opacity: 0; } }
</style>
