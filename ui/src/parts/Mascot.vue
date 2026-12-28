<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import type { Pose } from "../lib/mascot";

/** Toujours décoratif : le texte voisin dit la même chose. */
const props = defineProps<{ pose: Pose }>();
const files = import.meta.glob<string>("../assets/mascotte/*.webp", { eager: true, query: "?url", import: "default" });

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
    :src="files[`../assets/mascotte/${shown}.webp`]"
    width="440"
    height="440"
    alt=""
    decoding="async"
    draggable="false"
    @click="tickle"
  />
</template>

<style scoped>
.mascot { display: block; object-fit: contain; object-position: left bottom; scale: var(--forward) 1; transform-origin: 50% 100%; user-select: none; animation: settle 0.2s ease-out; }
@keyframes settle { from { opacity: 0; } }
.dort { animation: settle 0.2s ease-out, breathe 4.5s ease-in-out infinite; }
@keyframes breathe { 50% { transform: scale(1.008, 1.022); } }
.rigole { animation: laugh 0.35s ease-in-out 6; }
@keyframes laugh { 50% { transform: translateY(-3%) rotate(-1.5deg); } }
</style>
