<script setup lang="ts">
import { computed } from "vue";
import type { AppSnapshot } from "../contract/contract";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { emptied } from "../lib/filter";
import { panelPose, readingPose } from "../lib/mascot";
import { canLogin, expiredStores, headline, STORES, total } from "../lib/text";
import { game, route, type RouteName, ROUTES } from "../router";
import { app, checkNow, history, setPaused } from "../store";
import Scene, { type Place } from "./Scene.vue";
import Simulation from "./Simulation.vue";
import UpdateNotice from "./UpdateNotice.vue";

const props = defineProps<{ snapshot: AppSnapshot }>();
const state = computed(() => headline(props.snapshot, app.now));
const pose = computed(() =>
  game.value
    ? readingPose(props.snapshot, app.now)
    : emptied.value
      ? null
      : panelPose(route.value, props.snapshot, app.now, history.value?.items.length ?? null),
);
const PLACES: Record<RouteName, Place> = { accueil: "ile", historique: "terrier", comptes: "cabane", reglages: "atelier" };
const paused = computed(() => props.snapshot.phase === "paused");
const working = computed(() => ["checking", "claiming"].includes(props.snapshot.phase) || app.pending.has("check"));
const updating = computed(() => ["downloading", "installing"].includes(props.snapshot.update?.stage ?? ""));
const blocked = computed(() => working.value || updating.value || props.snapshot.phase === "offline");

const notes = computed(() => {
  const accounts = props.snapshot.accounts;
  const expired = expiredStores(props.snapshot);
  const connected = accounts.filter((a) => canLogin(a.store, props.snapshot.settings) && a.state === "connected").length;
  const saved = history.value?.saved ?? [];
  return {
    accueil: "",
    historique: saved.length > 1 ? t("note.games", { n: history.value?.items.length ?? 0 }) : saved.length === 1 ? t("note.saved", { amount: total(saved) }) : "",
    comptes: expired[1]
      ? t("note.relogins", { n: expired.length })
      : expired[0]
        ? t("note.relogin", { store: STORES[expired[0]] })
        : connected === 0
          ? t("note.none_connected")
          : t("note.connected", { n: connected }),
    reglages: "",
  };
});
</script>

<template>
  <header class="side">
    <Simulation v-if="snapshot.dry_run" />
    <Scene v-if="pose" class="pose" :place="game ? 'lecture' : PLACES[route]" :pose="pose" />
    <div class="status">
      <div role="status">
        <p class="lead-title">{{ state.title }}</p>
        <p class="detail dim">{{ state.detail }}</p>
        <p v-for="line in state.more" :key="line" class="more dim">{{ line }}</p>
      </div>
      <div class="controls">
        <button v-if="!paused" class="quiet" type="button" :aria-disabled="blocked" @click="blocked || checkNow()">
          <Icon :name="working ? 'spin' : 'refresh'" />{{ t("button.check") }}
        </button>
        <button key="pause" class="quiet" type="button" @click="setPaused(!paused)">
          <Icon :name="paused ? 'play' : 'pause'" />{{ t(paused ? "button.resume" : "button.pause") }}
        </button>
      </div>
    </div>
    <UpdateNotice class="news" :snapshot="snapshot" announce />
    <nav :aria-label="t('nav.label')">
      <a
        v-for="item in ROUTES"
        :key="item.name"
        :href="`#/${item.name}`"
        :aria-current="route === item.name ? (game ? 'true' : 'page') : undefined"
      >
        {{ t(`nav.${item.name}`) }}<small v-if="notes[item.name]" class="dim">{{ notes[item.name] }}</small>
      </a>
    </nav>
  </header>
</template>

<style scoped>
/* Le raton prend la place qui reste, et s'efface plutôt que de pousser le texte. */
.pose { flex: 0 1 calc(var(--panel) * 0.87); margin-block-start: auto; margin-inline: calc(var(--panel-pad) * -1); }
.pose + .status { margin-top: -0.7rem; }
.status { flex: none; margin-block: auto; }
.detail { margin-top: 0.9rem; text-wrap: balance; }
.more { margin-top: 0.25rem; text-wrap: balance; }
.controls { display: flex; flex-wrap: wrap; gap: 0.4rem; margin-block-start: 1.3rem; margin-inline-end: -0.95rem; }
.controls .quiet { gap: 0.4rem; padding-inline: 0.55rem; }
.news.shown { flex: none; margin-block-end: 0.9rem; padding-block-start: 0.8rem; border-top: 1px solid var(--line); }
nav { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0.15rem; margin: 0 -0.75rem; }
a { display: flex; justify-content: space-between; align-items: baseline; gap: 0.6rem; padding: 0.5rem 0.75rem; border-radius: 8px; text-decoration: none; }
a:hover { background: #222426; }
a[aria-current] { background: var(--lift); font-weight: 600; }
a:focus-visible { outline-offset: -2px; }
small { overflow: hidden; text-overflow: ellipsis; font-size: 0.86rem; font-weight: 400; white-space: nowrap; }
</style>
