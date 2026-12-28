<script setup lang="ts">
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onMounted, onUnmounted, ref } from "vue";
import head from "../assets/tete.webp";

const LABELS = { minimize: "Réduire", maximize: "Agrandir", restore: "Restaurer", close: "Fermer" };

// Dans un navigateur, la barre s'affiche mais ne commande rien.
const shell = isTauri() ? getCurrentWindow() : null;
const maximized = ref(false);
const active = ref(document.hasFocus());

const measure = async (): Promise<void> => void (maximized.value = (await shell?.isMaximized().catch(() => false)) ?? false);
const wake = (): void => void (active.value = true);
const sleep = (): void => void (active.value = false);
onMounted(() => {
  void measure();
  addEventListener("resize", measure);
  addEventListener("focus", wake);
  addEventListener("blur", sleep);
});
onUnmounted(() => {
  removeEventListener("resize", measure);
  removeEventListener("focus", wake);
  removeEventListener("blur", sleep);
});
</script>

<template>
  <div class="bar" :class="{ asleep: !active }" data-tauri-drag-region>
    <p><img :src="head" width="22" height="22" alt="" />razzia</p>
    <button type="button" :aria-label="LABELS.minimize" :title="LABELS.minimize" @click="shell?.minimize()">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.500h10" /></svg>
    </button>
    <button
      type="button"
      :aria-label="maximized ? LABELS.restore : LABELS.maximize"
      :title="maximized ? LABELS.restore : LABELS.maximize"
      @click="shell?.toggleMaximize()"
    >
      <svg viewBox="0 0 10 10" aria-hidden="true">
        <path v-if="maximized" d="M.5 2.500h7v7h-7zM2.500 2.500v-2h7v7h-2" />
        <path v-else d="M.5.5h9v9h-9z" />
      </svg>
    </button>
    <button type="button" :aria-label="LABELS.close" :title="LABELS.close" @click="shell?.close()">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M.5.5l9 9M9.500.5l-9 9" /></svg>
    </button>
  </div>
</template>

<style scoped>
.bar { display: flex; flex: none; height: var(--bar); background: #1f4d3e; color: var(--text); user-select: none; transition: background 0.15s, color 0.15s; }
.asleep { background: #182b25; color: #a7b8b1; }
/* Sans pointeur propre, le texte laisse passer le déplacement de la fenêtre. */
p { display: flex; align-items: center; gap: 0.55rem; margin-inline-end: auto; padding-inline-start: 0.75rem; font: 600 13px/1 var(--display); pointer-events: none; }
.asleep img { opacity: 0.7; }
button { display: grid; place-items: center; width: 46px; padding: 0; border: 0; background: none; cursor: default; transition: background 0.1s; }
button:hover { background: #33755f; color: #fff; }
button:active { background: #15382c; color: var(--text); }
button:focus-visible { outline-offset: -3px; }
svg { width: 10px; height: 10px; fill: none; stroke: currentColor; }
path { shape-rendering: crispEdges; }
button:last-child path { shape-rendering: auto; }
@media (forced-colors: active) {
  .bar { border-bottom: 1px solid CanvasText; }
  button:hover { background: Highlight; color: HighlightText; }
}
</style>
