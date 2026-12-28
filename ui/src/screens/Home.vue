<script setup lang="ts">
import { computed } from "vue";
import type { AppSnapshot, OfferView } from "../contract/contract";
import { t } from "../i18n";
import { consentFirst } from "../lib/consent";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { statePose } from "../lib/mascot";
import { filters, isActive, keep } from "../lib/filter";
import { act, waiting } from "../lib/task";
import { canRetry, expiredStores, failureText, modeOf, needsLogin, needsUser, noAccount, statusText, STORE_IDS, storeList, STORES, taskText, titleOf } from "../lib/text";
import { dayAndTime, moment, remaining } from "../lib/time";
import DlcNote from "../parts/DlcNote.vue";
import NoMatch from "../parts/NoMatch.vue";
import HideButton from "../parts/HideButton.vue";
import OwnedButton from "../parts/OwnedButton.vue";
import UndoButton from "../parts/UndoButton.vue";
import Scene from "../parts/Scene.vue";
import FilterBar from "../parts/FilterBar.vue";
import GameLink from "../parts/GameLink.vue";
import { app } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

// Un abonnement à retirer n'expire pas : le jeu est déjà acquis.
const hasDeadline = (offer: OfferView): boolean => offer.action !== "marketing_opt_out";
const end = (offer: OfferView): number =>
  offer.ends_at && hasDeadline(offer) ? Date.parse(offer.ends_at) : Infinity;
const ended = (offer: OfferView): boolean => end(offer) <= app.now;
const tasks = computed(() =>
  props.snapshot.current.filter((o) => needsUser(o, props.snapshot)).sort((a, b) => end(a) - end(b) || 0),
);
const first = computed(() => tasks.value[0]);
const next = computed(() => tasks.value.slice(1));
const failed = computed(() => props.snapshot.current.filter((o) => o.state === "failed"));
const shelf = computed(() =>
  props.snapshot.current.filter((o) => o.state !== "failed" && !needsUser(o, props.snapshot)),
);
// Un filtre ne touche que les jeux tranquilles : ni ce qui attend une action, ni un échec.
const shown = computed(() => keep(shelf.value, filters.accueil));
const empty = computed(() => {
  const { current, upcoming, phase, last_check_at: last, failing_stores: failing, settings } = props.snapshot;
  if (current.length + upcoming.length > 0) return null;
  const followed = STORE_IDS.filter((store) => settings.modes[store] !== "off");
  const why =
    phase === "checking"
      ? "checking"
      : last === null
        ? "first"
        : followed.length === 0
          ? "off"
          : followed.every((store) => failing.includes(store))
            ? "failing"
            : "none";
  return { what: t(`empty.${why}.what`), todo: t(`empty.${why}.todo`) };
});

// Rien à montrer : il cherche encore, ou il revient bredouille.
const emptyPose = computed(() => {
  const pose = statePose(props.snapshot, app.now);
  if (pose !== "dort") return pose;
  return props.snapshot.last_check_at === null ? "patiente" : "perdu";
});

const notices = computed(() => {
  const { failing_stores: failing, phase } = props.snapshot;
  const found: { text: string; link?: string }[] = [];
  if (failing.length > 0 && phase !== "offline")
    found.push({ text: t("notice.failing", { n: failing.length, stores: storeList(failing) }) });
  const expired = expiredStores(props.snapshot).filter(
    (store) => !tasks.value.some((o) => o.store === store && needsLogin(o, props.snapshot)),
  );
  for (const store of expired)
    found.push({
      text: t(modeOf(props.snapshot.settings, store) === "auto" ? "notice.expired.auto" : "notice.expired.notify", { store: STORES[store] }),
      link: t("button.relogin"),
    });
  if (noAccount(props.snapshot) && !tasks.value.some((o) => needsLogin(o, props.snapshot)))
    found.push({ text: t("notice.no_account"), link: t("notice.connect") });
  return found;
});
</script>

<template>
  <div class="home">
    <h1 class="sr">{{ t("nav.accueil") }}</h1>

    <ul v-if="notices.length" class="notices">
      <li v-for="notice in notices" :key="notice.text">
        <Icon name="alert" />
        <p class="prose">{{ notice.text }} <a v-if="notice.link" href="#/comptes">{{ notice.link }}</a></p>
      </li>
    </ul>

    <section v-if="first" :key="first.id" class="focus card" :data-game="first.id" aria-labelledby="todo">
      <Cover :id="first.id" class="art" :url="first.cover_url" :kind="first.kind" :store="first.store" whole />
      <div>
        <p class="dim name"><GameLink :id="first.id" :title="titleOf(first)" :kind="first.kind" /></p>
        <DlcNote :item="first" />
        <h2 id="todo" class="screen-title">{{ taskText(first, snapshot).what }}</h2>
        <p class="todo">{{ taskText(first, snapshot).todo }}</p>
        <div class="choice">
          <button class="go" type="button" :aria-disabled="waiting(first, snapshot)" @click="act(first, snapshot)">
            <template v-if="waiting(first, snapshot)">{{ t("button.window_open") }}</template>
            <template v-else>{{ taskText(first, snapshot).button }}<Icon v-if="!consentFirst(first.store, first, snapshot)" name="open" /></template>
          </button>
          <div class="others">
            <OwnedButton :offer="first" :snapshot="snapshot" />
            <HideButton :offer="first" :snapshot="snapshot" />
          </div>
        </div>
        <p v-if="!hasDeadline(first)" class="dim">{{ t("home.kept") }}</p>
        <p v-else-if="first.ends_at && ended(first)" class="dim">{{ t("home.ended_at", { when: moment(first.ends_at, app.now) }) }}</p>
        <p v-else-if="first.ends_at" class="dim">
          {{ t("home.ends_at", { left: remaining(first.ends_at, app.now) ?? "", when: moment(first.ends_at, app.now) }) }}
        </p>
        <p v-else class="dim">{{ t("home.end_unknown") }}</p>
      </div>
    </section>

    <section v-if="next.length" class="rows aside">
      <h2 class="section-title">{{ t("home.next") }}</h2>
      <ul>
        <li v-for="offer in next" :key="offer.id" class="card" :data-game="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div class="text">
            <h3 class="item-title"><GameLink :id="offer.id" :title="titleOf(offer)" :kind="offer.kind" /></h3>
            <DlcNote :item="offer" />
            <p class="dim small">{{ taskText(offer, snapshot).what }}</p>
            <OwnedButton :offer="offer" :snapshot="snapshot" row />
            <HideButton :offer="offer" :snapshot="snapshot" row />
          </div>
          <span v-if="hasDeadline(offer)" class="left dim">{{ remaining(offer.ends_at, app.now) }}</span>
          <button class="quiet" type="button" :aria-disabled="waiting(offer, snapshot)" @click="act(offer, snapshot)">
            {{ waiting(offer, snapshot) ? t("button.window_open") : taskText(offer, snapshot).button
            }}<span class="sr">{{ ` : ${titleOf(offer)}` }}</span>
          </button>
        </li>
      </ul>
    </section>

    <section v-if="failed.length" class="rows failed">
      <h2 class="section-title">{{ t("home.failed") }}</h2>
      <ul>
        <li v-for="offer in failed" :key="offer.id" class="card" :data-game="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div v-if="offer.failure" class="text">
            <h3 class="item-title"><GameLink :id="offer.id" :title="titleOf(offer)" :kind="offer.kind" /></h3>
            <DlcNote :item="offer" />
            <p class="small prose">{{ t("sentence", { text: failureText(offer.failure, offer.store).what }) }}</p>
            <p class="dim small prose">{{ failureText(offer.failure, offer.store).todo }}</p>
            <OwnedButton :offer="offer" :snapshot="snapshot" row />
            <HideButton :offer="offer" :snapshot="snapshot" row />
          </div>
          <span class="left dim">{{ remaining(offer.ends_at, app.now) }}</span>
          <button
            v-if="canRetry(offer)"
            class="quiet"
            type="button"
            :aria-disabled="waiting(offer, snapshot)"
            @click="act(offer, snapshot)"
          >
            {{ waiting(offer, snapshot) ? t("button.window_open") : t("button.open", { store: STORES[offer.store] })
            }}<span class="sr">{{ ` : ${titleOf(offer)}` }}</span>
          </button>
        </li>
      </ul>
    </section>

    <section v-if="shelf.length" class="shelf">
      <div class="top">
        <h2 class="section-title">{{ t("home.current") }}</h2>
        <FilterBar :games="shelf" :filter="filters.accueil" />
      </div>
      <NoMatch v-if="shown.length === 0" place="ile" />
      <!-- Filtrée, la grille garde ses colonnes : les cartes ne changent pas de taille. -->
      <ul v-else :style="{ '--n': isActive(filters.accueil) ? shelf.length : shown.length }" :class="{ steady: isActive(filters.accueil) }">
        <li v-for="offer in shown" :key="offer.id" class="card" :data-game="offer.id">
          <Cover :id="offer.id" :url="offer.cover_url" :kind="offer.kind" :store="offer.store" whole />
          <h3 class="item-title"><GameLink :id="offer.id" :title="titleOf(offer)" :kind="offer.kind" :store="STORES[offer.store]" /></h3>
          <DlcNote :item="offer" />
          <p class="dim small starts">
            {{ ended(offer) ? t("offer.ended") : offer.ends_at ? t("offer.left", { left: remaining(offer.ends_at, app.now) ?? "" }) : t("offer.end_unknown") }}
          </p>
          <p class="mark small" :class="statusText(offer, snapshot).icon">
            <Icon :name="statusText(offer, snapshot).icon" />{{ statusText(offer, snapshot).text }}<UndoButton :offer="offer" />
          </p>
        </li>
      </ul>
    </section>

    <section v-if="snapshot.upcoming.length" class="rows upcoming" :class="{ aside: shelf.length }">
      <h2 class="section-title">{{ t("home.upcoming") }}</h2>
      <ul>
        <li v-for="offer in snapshot.upcoming" :key="offer.id" class="card" :data-game="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div class="text">
            <h3 class="item-title"><GameLink :id="offer.id" :title="titleOf(offer)" :kind="offer.kind" /></h3>
            <DlcNote :item="offer" />
            <p class="dim small">
              {{ STORES[offer.store] }} · {{ offer.starts_at ? t("offer.starts", { when: dayAndTime(offer.starts_at, app.now) }) : t("offer.start_unknown") }}
            </p>
          </div>
        </li>
      </ul>
    </section>

    <section v-if="empty" class="empty">
      <Scene class="big" place="ile" :pose="emptyPose" />
      <h2 class="screen-title">{{ empty.what }}</h2>
      <p class="dim prose">{{ empty.todo }}</p>
    </section>
  </div>
</template>

<style scoped>
.home { display: grid; grid-template-columns: minmax(0, 1fr); gap: 2rem clamp(2rem, 4vw, 5rem); align-items: start; }

.notices { display: grid; gap: 0.6rem; }
.notices li { display: flex; gap: 0.7rem; }
.notices .icon { margin-top: 0.17em; }

.focus {
  display: grid;
  grid-template-columns: clamp(12rem, min(19vw, 31vh), 24rem) minmax(0, 1fr);
  gap: clamp(1.6rem, 2.6vw, 3.6rem);
  align-items: center;
  animation: arrive 0.22s ease-out;
}
@keyframes arrive { from { opacity: 0; translate: 0 10px; } }
.name { overflow-wrap: anywhere; }
.focus h2 { margin: 0.35rem 0 0.7rem; }
.todo { max-width: 44ch; font-size: 1.07rem; text-wrap: pretty; }
/* Les choix discrets passent ensemble à la ligne, alignés sur le texte. */
.choice { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem 1.1rem; margin-block: 1.4rem 1rem; }
.others { display: flex; flex-wrap: wrap; align-items: center; margin-inline-start: -0.7rem; }
.others :deep(p) { flex: 1 0 100%; margin-inline-start: 0.7rem; }

.rows li { display: flex; align-items: center; gap: 1rem; padding: 0.42rem 0; }
.thumb { width: 2.9rem; border-radius: 6px; }
.text { flex: 1; min-width: 0; }
.rows .quiet { flex: none; min-width: 8.6rem; white-space: nowrap; }
.left { font-variant-numeric: tabular-nums; white-space: nowrap; }
.failed { max-width: 62rem; }
.failed li { padding: 0.7rem 0; }

.shelf ul { display: grid; max-width: calc(var(--n) * clamp(14.5rem, 17vw, 22rem)); grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: 1.6rem clamp(1rem, 1.6vw, 2rem); }
.shelf .steady { grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr)); }
.top { display: flex; flex-wrap: wrap; align-items: center; gap: 0.4rem 1.2rem; margin-bottom: 0.8rem; }
.top h2 { margin: 0; }
.shelf h3 { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; margin-top: 0.8rem; font-size: 1.14rem; }
.mark { display: flex; align-items: baseline; gap: 0.45rem; margin-top: 0.45rem; }
.mark .icon { position: relative; top: 0.17em; }
.mark.check .icon, .mark.spin .icon { color: var(--accent); }

.empty p { margin-top: 0.7rem; }

@media (min-width: 1700px) {
  .home:not(:has(.aside .quiet)) { grid-template-columns: minmax(0, 1fr) 25rem; }
  .home:not(:has(.aside .quiet)) > * { grid-column: 1 / -1; }
  .home:not(:has(.aside .quiet)) > .shelf:has(+ .aside) { grid-column: 1; }
  .home:not(:has(.aside .quiet)) > .aside { grid-column: 2; }
  .thumb { width: 3.8rem; border-radius: 8px; }
  .rows li { padding: 0.6rem 0; }
}
/* Avec des boutons, la liste prend plus de place : en dessous, la carte d'action serait trop serrée. */
@media (min-width: 2100px) {
  .home:has(.aside .quiet) { grid-template-columns: minmax(0, 1fr) 35rem; }
  .home:has(.aside .quiet) > * { grid-column: 1 / -1; }
  .home:has(.aside .quiet) > :is(.focus, .shelf):has(+ .aside) { grid-column: 1; }
  .home:has(.aside .quiet) > .aside { grid-column: 2; }
}
@media (min-width: 1700px) and (max-width: 2099px) {
  .rows { max-width: 62rem; }
}
</style>
