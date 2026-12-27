<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { OfferId, OfferKind } from "../contract/contract";
import { motif, MOTIF_VIEW } from "./motif";

const props = defineProps<{ id: OfferId; url: string | null; kind?: OfferKind }>();
const broken = ref(false);
watch(() => props.url, () => (broken.value = false));
const shapes = computed(() => motif(props.id));
</script>

<template>
  <span class="cover" aria-hidden="true">
    <img
      v-if="url && !broken"
      :src="url"
      alt=""
      decoding="async"
      referrerpolicy="no-referrer"
      @error="broken = true"
    />
    <svg v-else-if="kind === 'mystery'" :viewBox="MOTIF_VIEW" preserveAspectRatio="xMidYMid slice">
      <path class="mark" d="M39.5 56a10.5 10.5 0 1 1 15.4 9.1c-3.5 2.1-4.9 4.2-4.9 8.4" />
      <path class="t3" d="M47.4 77.5h5.2v5.2h-5.2z" />
    </svg>
    <svg v-else :viewBox="MOTIF_VIEW" preserveAspectRatio="xMidYMid slice">
      <template v-for="(shape, i) in shapes" :key="i">
        <circle v-if="shape.c" :class="`t${shape.tone}`" :cx="shape.c[0]" :cy="shape.c[1]" :r="shape.c[2]" />
        <path v-else :class="`t${shape.tone}`" :d="shape.d" />
      </template>
    </svg>
  </span>
</template>

<style scoped>
.cover { display: block; overflow: hidden; background: var(--cover-0); }
.cover > * { display: block; width: 100%; height: 100%; object-fit: cover; }
.t1 { fill: var(--cover-1); }
.t2 { fill: var(--cover-2); }
.t3 { fill: var(--cover-3); }
.mark { fill: none; stroke: var(--cover-3); stroke-width: 5.2; }
</style>
