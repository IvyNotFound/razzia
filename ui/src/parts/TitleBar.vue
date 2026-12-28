<script setup lang="ts">
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onMounted, onUnmounted, ref } from "vue";
import head from "../assets/tete.webp";
import { t } from "../i18n";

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
    <button type="button" :aria-label="t('window.minimize')" :title="t('window.minimize')" @click="shell?.minimize()">
      <i class="line" />
    </button>
    <button
      type="button"
      :aria-label="maximized ? t('window.restore') : t('window.maximize')"
      :title="maximized ? t('window.restore') : t('window.maximize')"
      @click="shell?.toggleMaximize()"
    >
      <i :class="maximized ? 'pair' : 'square'" />
    </button>
    <button type="button" :aria-label="t('window.close')" :title="t('window.close')" @click="shell?.close()">
      <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M2.5 2.5l9 9M11.5 2.5l-9 9" /></svg>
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
/*
 * Des bordures et non un SVG : Windows à 125 % coupe un trait posé au bord d'un SVG, alors que le navigateur
 * cale toujours une bordure sur des pixels entiers, au moins un. La croix, en biais, garde une marge de 2 px.
 */
i { position: relative; display: block; width: 10px; height: 10px; }
.line { height: 0; border-top: 1px solid; }
.square, .pair::before { border: 1px solid; }
.pair::before { content: ""; position: absolute; inset: 2px 2px 0 0; }
.pair::after { content: ""; position: absolute; inset: 0 0 2px 2px; border: 1px solid; border-color: currentColor currentColor transparent transparent; }
svg { width: 14px; height: 14px; fill: none; stroke: currentColor; }
@media (forced-colors: active) {
  .bar { border-bottom: 1px solid CanvasText; }
  button:hover { background: Highlight; color: HighlightText; }
}
</style>
