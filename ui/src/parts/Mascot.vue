<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import type { Pose } from "../lib/mascot";

/** Toujours décoratif : le texte voisin dit la même chose. */
const props = defineProps<{ pose: Pose }>();
const files = import.meta.glob<string>("../assets/{mascotte,tutoriel}/*.webp", { eager: true, query: "?url", import: "default" });
const file = (pose: Pose): string | undefined => files[`../assets/mascotte/${pose}.webp`] ?? files[`../assets/tutoriel/${pose}.webp`];

// Clin d'œil : chatouillé cinq fois, le raton endormi rit.
const laughing = ref(false);
let tickles = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
function tickle(): void {
  if (props.pose !== "dort") return;
  clearTimeout(timer);
  laughing.value = ++tickles >= 5;
  timer = setTimeout(calm, laughing.value ? 2200 : 1500);
}
function calm(): void {
  clearTimeout(timer);
  tickles = 0;
  laughing.value = false;
}
watch(() => props.pose, calm);
onUnmounted(calm);

const shown = computed(() => (laughing.value ? "rigole" : props.pose));
</script>

<template>
  <img
    :key="shown"
    class="mascot"
    :class="shown"
    :src="file(shown)"
    width="440"
    height="440"
    alt=""
    decoding="async"
    draggable="false"
    @click="tickle"
  />
</template>

<style scoped>
/*
 * Tout part des pattes. Trois propriétés indépendantes se combinent : `transform` respire, `rotate` penche,
 * `translate` sautille. Un geste à l'arrivée, un long repos, puis il revient de loin en loin.
 */
.mascot {
  /* Une douce accélération, mais en 32 pas : entre deux pas rien n'est redessiné, soit cinq fois moins de calcul. */
  --soft: linear(0 0% 3.125%, 0.003 3.125% 6.25%, 0.01 6.25% 9.375%, 0.023 9.375% 12.5%, 0.041 12.5% 15.625%, 0.063 15.625% 18.75%, 0.09 18.75% 21.875%, 0.121 21.875% 25%, 0.156 25% 28.125%, 0.194 28.125% 31.25%, 0.236 31.25% 34.375%, 0.28 34.375% 37.5%, 0.326 37.5% 40.625%, 0.375 40.625% 43.75%, 0.424 43.75% 46.875%, 0.475 46.875% 50%, 0.525 50% 53.125%, 0.576 53.125% 56.25%, 0.625 56.25% 59.375%, 0.674 59.375% 62.5%, 0.72 62.5% 65.625%, 0.764 65.625% 68.75%, 0.806 68.75% 71.875%, 0.844 71.875% 75%, 0.879 75% 78.125%, 0.91 78.125% 81.25%, 0.937 81.25% 84.375%, 0.959 84.375% 87.5%, 0.977 87.5% 90.625%, 0.99 90.625% 93.75%, 0.997 93.75% 96.875%, 1 96.875% 100%);
}
.mascot { --breath: 5.5s; display: block; object-fit: contain; object-position: left bottom; scale: var(--forward) 1; transform-origin: 50% 98%; user-select: none; }
.mascot { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite; }
@keyframes settle { from { opacity: 0; } }
@keyframes breathe { 50% { transform: scale(1.005, 1.012); } }

.dort { animation: settle 0.2s ease-out, doze 4.5s var(--soft) infinite; }
@keyframes doze { 50% { transform: scale(1.008, 1.022); } }
.pause { animation: settle 0.2s ease-out, doze 6s var(--soft) infinite; }
.rigole { animation: laugh 0.35s var(--soft) 6; }
@keyframes laugh { 50% { transform: translateY(-3%) rotate(-1.5deg); } }

/* Salue ou regarde des deux côtés */
.bienvenue, .collection { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, sway 16s 0.3s var(--soft) infinite; }
@keyframes sway { 0%, 22%, 100% { rotate: 0deg; } 5% { rotate: 1.6deg; } 11% { rotate: -1.4deg; } 17% { rotate: 0.8deg; } }
.recherche, .verification { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, peer 14s 0.3s var(--soft) infinite; }
@keyframes peer { 0%, 40%, 100% { rotate: 0deg; } 8%, 16% { rotate: 1.8deg; } 25%, 33% { rotate: -1.4deg; } }
.patiente { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, rock 9s var(--soft) infinite; }
@keyframes rock { 25% { rotate: 0.8deg; } 75% { rotate: -0.8deg; } }

/* Penche la tête et y reste un moment */
.perdu, .reflechit, .mystere { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, ponder 13s 0.4s var(--soft) infinite; }
@keyframes ponder { 0%, 60%, 100% { rotate: 0deg; } 10%, 48% { rotate: -1.8deg; } }
/* Avance vers ce qu'il montre */
.pointe, .horloge, .connecte { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, lean 14s 0.3s var(--soft) infinite; }
@keyframes lean { 0%, 26%, 100% { rotate: 0deg; } 7%, 16% { rotate: 1.8deg; } }

/* Petits sauts, retombée souple */
.pret, .ajout, .a_toi { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, hop 0.7s 0.2s ease-out; }
@keyframes hop { 40% { translate: 0 -3%; } 75% { translate: 0 0; scale: calc(var(--forward) * 1.012) 0.985; } }
.previent { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, ring 18s 0.2s ease-out infinite; }
@keyframes ring { 0%, 6%, 100% { translate: 0 0; rotate: 0deg; } 1.5% { translate: 0 -2.2%; rotate: 1deg; } 3% { translate: 0 0; rotate: -0.6deg; } 4.5% { translate: 0 -1.4%; rotate: 0.6deg; } }
.presse { animation: settle 0.2s ease-out, breathe 4s var(--soft) infinite, trot 12s 0.2s var(--soft) infinite; }
@keyframes trot { 0%, 10%, 100% { translate: 0 0; rotate: 0deg; } 1.25%, 6.25% { translate: 0 -1.2%; rotate: 0.6deg; } 2.5%, 7.5% { translate: 0 0; } 3.75%, 8.75% { translate: 0 -1.2%; rotate: -0.6deg; } 5% { translate: 0 0; } }

/* Se tasse un peu, une fois */
.desole { animation: settle 0.2s ease-out, breathe 6.5s var(--soft) infinite, slump 1.4s 0.3s var(--soft) forwards; }
@keyframes slump { to { scale: calc(var(--forward) * 1.004) 0.985; } }
.refuse_pub, .cache_yeux { animation: settle 0.2s ease-out, breathe var(--breath) var(--soft) infinite, shake 0.9s 0.3s var(--soft); }
@keyframes shake { 25% { rotate: -1.2deg; } 60% { rotate: 1deg; } }
</style>
