<script setup lang="ts">
import { computed } from "vue";
import type { AppSnapshot } from "../contract/contract";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { useSettings } from "../lib/settings";
import { idleMemory, STORE_IDS, STORES } from "../lib/text";
import EpicConsent from "../parts/EpicConsent.vue";
import LanguagePicker from "../parts/LanguagePicker.vue";
import SteamOptions from "../parts/SteamOptions.vue";
import StoreLogo from "../parts/StoreLogo.vue";
import ModePicker from "../parts/ModePicker.vue";
import UpdateNotice from "../parts/UpdateNotice.vue";
import { app, openLink, searchUpdate } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const { draft, outcome, save } = useSettings(() => props.snapshot);

/**
 * One notice per store, in English as they write it. Epic: store agreement (legal.epicgames.com), reduced to the
 * brands shown here. GOG: gog.com footer. Steam: text required by Valve's branding guidelines.
 */
const RIGHTS = [
  "Epic, Epic Games and their respective logos are trademarks or registered trademarks of Epic Games, Inc. and its affiliates in the United States of America and elsewhere.",
  "© GOG sp. z o.o. All rights reserved.",
  "©2026 Valve Corporation. Steam and the Steam logo are trademarks and/or registered trademarks of Valve Corporation in the U.S. and/or other countries.",
];

const searching = computed(() => app.pending.has("update:search") || props.snapshot.update?.stage === "searching");

const INTERVALS = [60, 180, 360, 720, 1440];
const intervals = computed(() => [...new Set([...INTERVALS, draft.value.check_interval_minutes])]);
function every(minutes: number): string {
  if (minutes === 1440) return t("settings.interval.day");
  return minutes % 60 === 0 ? t("settings.interval.hours", { n: minutes / 60 }) : t("settings.interval.minutes", { n: minutes });
}

// The link goes where the language wants it.
const source = computed(() => t("settings.about.source", { link: "|" }).replace(/[\u2068\u2069]/g, "").split("|"));
</script>

<template>
  <header>
    <h1 class="screen-title">{{ t("nav.settings") }}</h1>
    <p class="dim">{{ t("settings.intro") }}</p>
  </header>
  <div class="saved" role="status"><p v-if="outcome"><Icon :name="outcome === 'saved' ? 'check' : 'alert'" />{{ t(`settings.${outcome}`) }}</p></div>

  <LanguagePicker v-model="draft.language" class="lone" @update:model-value="save" />

  <section>
    <h2 class="section-title">{{ t("settings.stores") }}</h2>
    <ul>
      <li v-for="store in STORE_IDS" :key="store">
        <div>
          <p class="store"><StoreLogo :store="store" quiet />{{ STORES[store] }}</p>
          <p v-if="store === 'steam' && draft.modes.steam === 'notify'" class="dim small">{{ t("settings.steam") }}</p>
          <EpicConsent v-if="store === 'epic'" class="small consent" />
        </div>
        <SteamOptions v-if="store === 'steam'" :draft="draft" @save="save" />
        <ModePicker v-else v-model="draft.modes[store]" :store="store" :aria-describedby="store === 'epic' ? 'epic-consent' : undefined" @update:model-value="save" />
      </li>
      <li>
        <div>
          <label for="open-in">{{ t("settings.open_in") }}</label>
          <p id="open-in-note" class="dim small">{{ t("settings.open_in.note") }}</p>
        </div>
        <select id="open-in" aria-describedby="open-in-note" v-model="draft.open_in" @change="save">
          <option v-for="where in ['client', 'web'] as const" :key="where" :value="where">{{ t(`settings.open_in.${where}`) }}</option>
        </select>
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">{{ t("settings.checks") }}</h2>
    <ul>
      <li>
        <div>
          <label for="interval">{{ t("settings.interval") }}</label>
          <p id="interval-note" class="dim small">{{ t("settings.interval.note") }}</p>
        </div>
        <select id="interval" aria-describedby="interval-note" v-model="draft.check_interval_minutes" @change="save">
          <option v-for="minutes in intervals" :key="minutes" :value="minutes">{{ every(minutes) }}</option>
        </select>
      </li>
      <li>
        <div>
          <label for="autostart">{{ t("settings.autostart") }}</label>
          <p id="autostart-note" class="dim small">{{ t("settings.autostart.note", { memory: idleMemory() }) }}</p>
        </div>
        <input id="autostart" v-model="draft.autostart" type="checkbox" role="switch" aria-describedby="autostart-note" @change="save" />
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">{{ t("settings.notifications") }}</h2>
    <ul>
      <li>
        <label for="acquired">{{ t("settings.notify_acquired") }}</label>
        <input id="acquired" v-model="draft.notify_acquired" type="checkbox" role="switch" @change="save" />
      </li>
      <li>
        <label for="action">{{ t("settings.notify_action") }}</label>
        <input id="action" v-model="draft.notify_action" type="checkbox" role="switch" @change="save" />
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">{{ t("settings.about") }}</h2>
    <p v-if="app.version" class="version" dir="ltr">Razzia <bdi>{{ app.version }}</bdi></p>
    <ul v-if="snapshot.update" class="updates">
      <li>
        <UpdateNotice v-if="snapshot.update.available" class="grow" :snapshot="snapshot" />
        <template v-else>
          <button class="quiet" type="button" :aria-disabled="searching" @click="searching || searchUpdate()">
            <Icon :name="searching ? 'spin' : 'refresh'" />{{ t("update.search") }}
          </button>
          <p class="latest" role="status"><template v-if="app.latest && !searching"><Icon name="check" />{{ t("update.latest") }}</template></p>
        </template>
      </li>
      <li>
        <div>
          <label for="updates">{{ t("settings.search_updates") }}</label>
          <p id="updates-note" class="dim small">{{ t("settings.search_updates.note") }}</p>
        </div>
        <input id="updates" v-model="draft.search_updates" type="checkbox" role="switch" aria-describedby="updates-note" @change="save" />
      </li>
      <li :class="{ asleep: !draft.search_updates }">
        <div>
          <label for="install-updates">{{ t("settings.install_updates") }}</label>
          <p id="install-updates-note" class="dim small">{{ t("settings.install_updates.note") }}</p>
        </div>
        <input id="install-updates" v-model="draft.install_updates" type="checkbox" role="switch" :disabled="!draft.search_updates" aria-describedby="install-updates-note" @change="save" />
      </li>
    </ul>
  </section>
  <div class="end">
    <section>
      <p class="prose">
        {{ t("settings.about.text") }} {{ source[0] }}<a href="https://www.gamerpower.com/">GamerPower.com</a>{{ source[1] }}
      </p>
      <div class="links">
        <button class="quiet" type="button" @click="app.tour = true">{{ t("settings.tour") }}</button>
        <button class="quiet" type="button" @click="openLink('project')">{{ t("settings.about.project") }}<Icon name="open" /></button>
        <button class="quiet" type="button" aria-describedby="bug-note" @click="openLink('bug')">{{ t("settings.about.bug") }}<Icon name="open" /></button>
      </div>
      <p id="bug-note" class="dim small bug">{{ t("settings.about.bug.note") }}</p>
    </section>
    <footer class="dim">
      <p v-for="right in RIGHTS" :key="right" lang="en" dir="ltr">{{ right }}</p>
      <p>{{ t("settings.about.brands") }}</p>
    </footer>
  </div>
</template>

<style scoped>
header p { margin-top: 0.4rem; }
section, header { max-width: 50rem; }
li { --inset: 1.9rem; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1.4rem; min-height: 3.6rem; padding: 0.5rem 0; border-top: 1px solid var(--line); }
/* Follows the scrolling and takes no space: the answer is visible wherever the setting is. */
.saved { position: sticky; top: 1rem; z-index: 2; align-self: flex-end; height: 0; margin-block: -1rem; }
.saved p { display: flex; align-items: center; gap: 0.5rem; padding: 0.45rem 0.8rem; border: 1px solid var(--edge); border-radius: 8px; background: var(--side); }
.saved .icon { color: var(--accent); }
.store { display: flex; align-items: center; gap: 0.6rem; }
/* “About” on the left, the notices at the right edge. They move below when space runs out. */
.end { display: flex; flex-wrap: wrap; margin-top: -0.8rem; align-items: flex-end; justify-content: space-between; gap: 2rem; }
.end section { flex: 1 1 36rem; }
footer { flex: 0 1 28rem; margin-inline-start: auto; font-size: 0.8rem; line-height: 1.4; text-align: right; text-wrap: balance; }
footer p + p { margin-top: 0.3rem; }
/* The English lines keep their reading direction, but align to the same edge as the others. */
:root:dir(rtl) footer { text-align: left; }
.version { width: fit-content; margin-bottom: 0.5rem; font-weight: 600; user-select: text; }
.links { display: flex; flex-wrap: wrap; gap: 0.6rem; margin-top: 1.1rem; }
.bug { margin-top: 0.6rem; }
.updates { margin-top: 0.8rem; }
.asleep { opacity: 0.5; }
.asleep label, .asleep input { cursor: default; }
.grow { flex: 1; }
.latest { display: flex; flex: 1; align-items: center; gap: 0.5rem; }
.latest .icon { color: var(--accent); }
li > label { flex: 1; }
li > div { flex: 1; min-width: 9rem; text-wrap: balance; }
.consent { max-width: 60ch; margin-top: 0.2rem; text-wrap: pretty; }
.lone { max-width: 50rem; }
</style>
