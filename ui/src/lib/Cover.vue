<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { OfferId, OfferKind, StoreId } from "../contract/contract";
import StoreLogo from "../parts/StoreLogo.vue";
import { motif, MOTIF_VIEW } from "./motif";

/** `whole` : une image en largeur est montrée entière au lieu d'être rognée. `store` : son logo, sur le bas de l'image. */
const props = defineProps<{ id: OfferId; url: string | null; kind?: OfferKind; whole?: boolean; store?: StoreId }>();
const broken = ref(false);
const wide = ref(false);
watch(
  () => props.url,
  () => (broken.value = wide.value = false),
);
function measure(event: Event): void {
  const image = event.target as HTMLImageElement;
  wide.value = image.naturalWidth > image.naturalHeight * 1.15;
}
const shapes = computed(() => motif(props.id));
</script>

<template>
  <span class="cover" :class="{ wide: wide && whole }" aria-hidden="true">
    <!-- Une image en largeur n'emplit pas le cadre : la même, agrandie et floue, prend le reste. -->
    <img v-if="url && !broken && wide && whole" class="fill" :src="url" alt="" decoding="async" referrerpolicy="no-referrer" />
    <img
      v-if="url && !broken"
      :src="url"
      alt=""
      loading="lazy"
      decoding="async"
      referrerpolicy="no-referrer"
      @load="measure"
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
    <span v-if="store" class="shade"><StoreLogo :store="store" quiet /></span>
  </span>
</template>

<style scoped>
.cover { position: relative; display: block; flex: none; overflow: hidden; aspect-ratio: 3 / 4; border-radius: 10px; background: var(--cover-0); }
.cover > img, .cover > svg { display: block; width: 100%; height: 100%; object-fit: cover; object-position: top; } /* le titre est presque toujours en haut */
.wide > img { position: relative; object-fit: contain; object-position: center; }
.wide > .fill { position: absolute; inset: 0; object-fit: cover; scale: 1.25; filter: blur(14px) brightness(0.72); }
/*
 * Le bas s'assombrit juste assez : même sur une image blanche, le haut du logo garde un contraste de 3.
 * Le dégradé finit au quart de l'image, ou un peu au-dessus du logo sur les plus petites.
 */
.shade {
  position: absolute;
  inset: auto 0 0;
  display: flex;
  align-items: end;
  justify-content: end;
  height: max(25%, 3.4rem);
  padding: 0.75rem;
  background: linear-gradient(to top, rgb(22 23 24 / 0.66), rgb(22 23 24 / 0.62) 30%, rgb(22 23 24 / 0.54) 62%, rgb(22 23 24 / 0.2) 84%, transparent);
  color: var(--text);
}
.t1 { fill: var(--cover-1); }
.t2 { fill: var(--cover-2); }
.t3 { fill: var(--cover-3); }
.mark { fill: none; stroke: var(--cover-3); stroke-width: 5.2; }
</style>
