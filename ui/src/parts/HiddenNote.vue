<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { t } from "../i18n";
import { app, restoreOffer } from "../store";

/** « Masqué », avec de quoi revenir en arrière. Le temps s'arrête sous la souris ou le clavier. */
const DELAY = 10_000;
const shown = computed(() => (app.hidden?.done ? app.hidden : null));
const held = ref(false);

let timer: ReturnType<typeof setTimeout> | undefined;
watch([shown, held], () => {
  clearTimeout(timer);
  if (!shown.value) held.value = false;
  else if (!held.value) timer = setTimeout(() => (app.hidden = null), DELAY);
});

async function undo(): Promise<void> {
  if (!shown.value) return;
  const { id } = shown.value;
  if (!(await restoreOffer(id))) return;
  // Le clavier retrouve l'offre revenue, dès que son état arrive.
  for (let i = 0; i < 10; i++) {
    const card = document.querySelector<HTMLElement>(`main:not([style*="none"]) [data-game="${CSS.escape(id)}"] a`);
    if (card) return card.focus();
    await new Promise((done) => setTimeout(done, 50));
  }
}
function shortcut(event: KeyboardEvent): void {
  if (!shown.value || event.key.toLowerCase() !== "z" || !(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey) return;
  event.preventDefault();
  void undo();
}
onMounted(() => addEventListener("keydown", shortcut));
onUnmounted(() => {
  removeEventListener("keydown", shortcut);
  clearTimeout(timer);
});
</script>

<template>
  <div class="hidden-note" :class="{ shown }" @pointerenter="held = true" @pointerleave="held = false" @focusin="held = true" @focusout="held = false">
    <p role="status">{{ shown ? t("hidden.done", { title: shown.title }) : "" }}</p>
    <button v-if="shown" class="quiet" type="button" aria-keyshortcuts="Control+Z" @click="undo">{{ t("button.cancel") }}</button>
  </div>
</template>

<style scoped>
.hidden-note { position: fixed; inset-block-end: 1.2rem; inset-inline: calc(var(--panel) + 1rem) 1rem; z-index: 5; width: fit-content; max-width: 34rem; margin-inline: auto; }
.shown { display: flex; align-items: center; gap: 1rem; padding: 0.5rem 0.5rem 0.5rem 1rem; border: 1px solid var(--edge); border-radius: 10px; background: var(--side); box-shadow: 0 0.6rem 1.8rem rgb(0 0 0 / 0.45); animation: rise 0.18s ease-out; }
.shown:dir(rtl) { padding: 0.5rem 1rem 0.5rem 0.5rem; }
p { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; }
button { flex: none; }
@keyframes rise { from { opacity: 0; translate: 0 8px; } }
@media (max-width: 760px) { .hidden-note { inset-inline: 1rem; } }
</style>
