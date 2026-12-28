<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { Genre, OfferKind, StoreId } from "../contract/contract";
import { t } from "../i18n";
import { choices, clearFilter, type Filter, isActive, toggle } from "../lib/filter";
import Icon from "../lib/Icon.vue";
import { STORES } from "../lib/text";
import StoreLogo from "./StoreLogo.vue";

const props = defineProps<{ games: { store: StoreId; kind: OfferKind; genre_codes: Genre[] }[]; filter: Filter }>();
const offered = computed(() => choices(props.games, props.filter));

const menu = ref<HTMLElement>();
const opener = ref<HTMLButtonElement>();
const first = ref<HTMLElement>();
const open = ref(false);
function outside(event: Event): void {
  if (open.value && !menu.value?.contains(event.target as Node)) open.value = false;
}
function escape(event: KeyboardEvent): void {
  if (event.key !== "Escape" || !open.value) return;
  event.preventDefault();
  open.value = false;
  opener.value?.focus();
}
onMounted(() => {
  addEventListener("pointerdown", outside);
  addEventListener("focusin", outside);
});
onUnmounted(() => {
  removeEventListener("pointerdown", outside);
  removeEventListener("focusin", outside);
});
function clear(): void {
  clearFilter(props.filter);
  open.value = false;
  // Ce bouton disparaît : le clavier reste sur la barre.
  first.value?.querySelector("button")?.focus();
}
</script>

<template>
  <div v-if="offered" ref="first" class="filters" role="group" :aria-label="t('filter.label')" @keydown="escape">
    <button
      v-for="store in offered.stores"
      :key="store"
      class="chip"
      type="button"
      :aria-pressed="filter.stores.includes(store)"
      @click="toggle(filter.stores, store)"
    >
      <StoreLogo :store="store" quiet />{{ STORES[store] }}
    </button>
    <button v-if="offered.dlc" class="chip" type="button" :aria-pressed="filter.dlc" @click="filter.dlc = !filter.dlc">DLC</button>
    <div v-if="offered.genres.length" ref="menu" class="menu">
      <button ref="opener" class="chip" type="button" aria-controls="genres" :aria-expanded="open" :class="{ on: filter.genres.length }" @click="open = !open">
        {{ t("game.genres") }}<template v-if="filter.genres.length"> · {{ filter.genres.length }}</template><Icon name="down" />
      </button>
      <fieldset v-if="open" id="genres">
        <legend class="sr">{{ t("game.genres") }}</legend>
        <label v-for="{ genre, count } in offered.genres" :key="genre" :class="{ none: count === 0 }">
          <input type="checkbox" :checked="filter.genres.includes(genre)" @change="toggle(filter.genres, genre)" />
          <span>{{ t(`genre.${genre}`) }}</span><span class="dim small">{{ count }}</span>
        </label>
      </fieldset>
    </div>
    <button v-if="isActive(filter)" class="plain" type="button" @click="clear">{{ t("filter.clear") }}</button>
  </div>
</template>

<style scoped>
.filters { display: flex; flex-wrap: wrap; align-items: center; gap: 0.45rem; }
.chip { --logo: 1.05rem; display: inline-flex; align-items: center; gap: 0.45rem; padding: 0.35rem 0.75rem; border: 1px solid var(--line); border-radius: 8px; background: none; color: var(--dim); transition: background 0.12s; }
.chip:hover { background: var(--lift); color: var(--text); }
.chip[aria-pressed="true"], .chip.on { border-color: var(--accent); background: var(--lift); color: var(--text); }
.plain { padding-block: 0.35rem; } /* même hauteur que les autres : la barre ne grandit pas */
.menu { position: relative; }
fieldset {
  position: absolute;
  inset: calc(100% + 0.4rem) auto auto 0;
  z-index: 3;
  display: grid;
  min-width: 14rem;
  max-height: min(24rem, 60vh);
  overflow: auto;
  padding: 0.4rem;
  border: 1px solid var(--edge);
  border-radius: 10px;
  background: var(--side);
}
fieldset:dir(rtl) { inset: calc(100% + 0.4rem) 0 auto auto; }
label { display: flex; align-items: center; gap: 0.6rem; padding: 0.4rem 0.6rem; border-radius: 6px; }
label:hover { background: var(--lift); }
label span:first-of-type { flex: 1; }
.none { color: var(--dim); }
input { width: 1.05rem; height: 1.05rem; margin: 0; accent-color: var(--accent); }
@media (max-width: 760px) {
  .filters { position: relative; }
  .menu { position: static; }
  fieldset, fieldset:dir(rtl) { inset: calc(100% + 0.4rem) 0 auto; }
}
@media (forced-colors: active) {
  .chip[aria-pressed="true"], .chip.on { border: 2px solid Highlight; }
}
</style>
