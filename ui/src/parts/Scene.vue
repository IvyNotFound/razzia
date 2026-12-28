<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import type { Pose } from "../lib/mascot";
import Mascot from "./Mascot.vue";

export type Place = "island" | "burrow" | "cabin" | "workshop" | "trail" | "reading";

/** The raccoon in its scenery. `near`: from 0 to 1, the far islands of the trail come closer. */
withDefaults(defineProps<{ place: Place; pose: Pose; near?: number }>(), { near: 0 });
const files = import.meta.glob<string>("../assets/decor/*.svg", { eager: true, query: "?url", import: "default" });
const plane = (place: Place, name: string): string | undefined => files[`../assets/decor/${place}-${name}.svg`];

// Parallax: one computation per frame, only when the mouse moves. CSS smooths it.
const world = ref<HTMLElement>();
const still = matchMedia("(prefers-reduced-motion: reduce)");
let frame = 0;
function look({ clientX, clientY }: PointerEvent): void {
  if (still.matches || frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    world.value?.style.setProperty("--x", (clientX / innerWidth - 0.5).toFixed(3));
    world.value?.style.setProperty("--y", (clientY / innerHeight - 0.5).toFixed(3));
  });
}
onMounted(() => addEventListener("pointermove", look, { passive: true }));
onUnmounted(() => {
  removeEventListener("pointermove", look);
  cancelAnimationFrame(frame);
});
</script>

<template>
  <div class="scene-room" aria-hidden="true">
    <div ref="world" class="world" :style="{ '--near': near }">
      <Transition name="place">
        <div :key="place" class="place" :class="place">
          <img v-if="plane(place, 'far')" class="far" :src="plane(place, 'far')" alt="" draggable="false" />
          <img :src="plane(place, 'ground')" alt="" draggable="false" />
          <Mascot :pose="pose" />
          <img class="front" :src="plane(place, 'front')" alt="" draggable="false" />
        </div>
      </Transition>
    </div>
  </div>
</template>

<style scoped>
/* The scene takes the available space without distortion, and disappears if it becomes unreadable. */
.scene-room { display: grid; place-items: end center; min-height: 0; container-type: size; pointer-events: none; }
.world { position: relative; width: min(100cqw, 115cqh); aspect-ratio: 460 / 400; scale: var(--forward) 1; }
@container (max-height: 80px) { .world { visibility: hidden; } }
.place { position: absolute; inset: 0; --at: 17.4%; --size: 65.2%; }
.burrow { --at: 15.2%; --size: 61.7%; }
.cabin { --at: 34.3%; --size: 59.1%; }
.workshop, .reading { --at: 33%; --size: 60%; }
.trail { --at: 32.6%; --size: 60.9%; }
.place > img { position: absolute; inset: 0; width: 100%; height: 100%; }
/* 336 out of 400: the ground line, shared by every pose. */
.place > .mascot { --forward: 1; inset: auto auto 16% var(--at); width: var(--size); height: auto; pointer-events: auto; }
.far, .front { transition: transform 0.5s ease-out; }
.far { transform: translate(calc(var(--x, 0) * -9px), calc(var(--y, 0) * -5px)); }
.front { transform: translate(calc(var(--x, 0) * 5px), 0); }
.trail > .far { transform-origin: 85% 80%; scale: calc(1 + var(--near) * 0.22); }

.place-enter-active, .place-leave-active { transition: opacity 0.2s ease-out, translate 0.2s ease-out; }
.place-enter-from { opacity: 0; translate: 10px 0; }
.place-leave-to { opacity: 0; translate: -10px 0; }
</style>
