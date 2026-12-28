<script setup lang="ts">
import { computed } from "vue";
import type { HistoryItem } from "../contract/contract";
import { t } from "../i18n";
import Cover from "../lib/Cover.vue";
import { followFocus } from "../lib/focus";
import { apiErrorText, money, STORES, total } from "../lib/text";
import { date, month } from "../lib/time";
import GameLink from "../parts/GameLink.vue";
import Scene from "../parts/Scene.vue";
import { app, history, loadHistory } from "../store";

const months = computed(() => {
  const groups: { title: string; items: HistoryItem[] }[] = [];
  for (const item of history.value?.items ?? []) {
    const title = month(item.acquired_at);
    const last = groups.at(-1);
    if (last?.title === title) last.items.push(item);
    else groups.push({ title, items: [item] });
  }
  return groups;
});
const count = computed(() => history.value?.items.length ?? 0);
</script>

<template>
  <section v-if="app.historyError && !history" role="alert">
    <Scene class="big" place="ile" pose="desole" />
    <h1 class="screen-title">{{ t("history.error") }}</h1>
    <p class="prose gap">{{ t("sentence", { text: apiErrorText(app.historyError).what }) }} {{ apiErrorText(app.historyError).todo }}</p>
    <button class="quiet" type="button" @click="followFocus(loadHistory)">{{ t("button.retry") }}</button>
  </section>

  <section v-else-if="!history" aria-busy="true">
    <h1 class="screen-title">{{ t("nav.historique") }}</h1>
    <p class="sr" role="status">{{ t("history.loading") }}</p>
    <ul class="grid ghosts" aria-hidden="true"><li v-for="i in 3" :key="i"><i class="ghost" /></li></ul>
  </section>

  <section v-else-if="count === 0">
    <Scene class="big" place="terrier" pose="perdu" />
    <h1 class="screen-title">{{ t("history.empty.what") }}</h1>
    <p class="dim prose gap">{{ t("history.empty.todo") }}</p>
  </section>

  <template v-else>
    <header>
      <h1 class="screen-title">{{ history.saved.length ? t("note.saved", { amount: total(history.saved) }) : t("nav.historique") }}</h1>
      <p class="dim">{{ t("history.count", { n: count }) }}</p>
    </header>
    <section v-for="group in months" :key="group.title" class="month">
      <h2 class="section-title">{{ group.title }}</h2>
      <ul class="grid">
        <li v-for="item in group.items" :key="item.id + item.acquired_at" class="card" :data-game="item.id">
          <Cover :id="item.id" :url="item.cover_url" :store="item.store" whole />
          <h3 class="item-title"><GameLink :id="item.id" :title="item.title" :store="STORES[item.store]" /></h3>
          <p class="dim small">{{ date(item.acquired_at) }}</p>
          <p v-if="item.original_price" class="small">{{ money(item.original_price) }}</p>
        </li>
      </ul>
    </section>
  </template>
</template>

<style scoped>
.ghosts { margin-top: 1.4rem; }
.gap { margin: 0.7rem 0 1.4rem; }
header p { margin-top: 0.4rem; }
.month { content-visibility: auto; contain-intrinsic-size: auto 22rem; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(9rem, 13rem)); gap: 1.6rem clamp(1rem, 1.4vw, 1.8rem); }
.grid h3 { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; margin-top: 0.7rem; }
.ghost { display: block; aspect-ratio: 4 / 5; border-radius: 10px; background: var(--cover-0); }
</style>
