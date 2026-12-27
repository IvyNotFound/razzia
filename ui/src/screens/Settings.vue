<script setup lang="ts">
import { computed, ref, toRaw, watch } from "vue";
import type { AppSnapshot, Settings, StoreId } from "../contract/contract";
import { modeOf, STORES } from "../lib/text";
import ModePicker from "../parts/ModePicker.vue";
import { saveSettings } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

function copy(settings: Settings): Settings {
  const clone = structuredClone(toRaw(settings));
  clone.modes.steam = modeOf(clone, "steam");
  return clone;
}
const draft = ref(copy(props.snapshot.settings));
const outcome = ref<"" | "saved" | "refused">("");
let waiting = 0;
let queue = Promise.resolve();

// Un état reçu pendant l'enregistrement ne doit pas annuler un choix plus récent.
watch(
  () => props.snapshot.settings,
  (settings) => {
    if (waiting === 0) draft.value = copy(settings);
  },
);

/** Chaque changement est enregistré aussitôt, l'un après l'autre. */
function save(): void {
  const wanted = structuredClone(toRaw(draft.value));
  waiting++;
  outcome.value = "";
  queue = queue.then(async () => {
    const ok = await saveSettings(wanted);
    waiting--;
    if (!ok) draft.value = copy(props.snapshot.settings);
    if (waiting === 0) outcome.value = ok ? "saved" : "refused";
  });
}

const STORE_IDS = Object.keys(STORES) as StoreId[];
const INTERVALS = [
  [60, "Toutes les heures"],
  [180, "Toutes les 3 heures"],
  [360, "Toutes les 6 heures"],
  [720, "Toutes les 12 heures"],
  [1440, "Une fois par jour"],
] as const;
const intervals = computed(() => {
  const current = draft.value.check_interval_minutes;
  const known = INTERVALS.some(([minutes]) => minutes === current);
  return known ? INTERVALS : [...INTERVALS, [current, `Toutes les ${current} minutes`] as const];
});
</script>

<template>
  <header>
    <h1 class="screen-title">Réglages</h1>
    <p class="dim" role="status">{{
      { "": "Chaque changement est enregistré aussitôt.", saved: "Enregistré", refused: "Le dernier changement n’a pas été enregistré." }[outcome]
    }}</p>
  </header>

  <section>
    <h2 class="section-title">Boutiques</h2>
    <ul>
      <li v-for="store in STORE_IDS" :key="store">
        <div>
          <p>{{ STORES[store].name }}</p>
          <p v-if="store === 'steam'" class="dim small">Vous ajoutez les jeux vous-même.</p>
        </div>
        <ModePicker v-model="draft.modes[store]" :store="store" @update:model-value="save" />
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">Contrôles</h2>
    <ul>
      <li>
        <label for="interval">Fréquence des contrôles</label>
        <select id="interval" v-model="draft.check_interval_minutes" @change="save">
          <option v-for="[minutes, text] in intervals" :key="minutes" :value="minutes">{{ text }}</option>
        </select>
      </li>
      <li>
        <label for="autostart">Démarrer avec Windows</label>
        <input id="autostart" v-model="draft.autostart" type="checkbox" role="switch" @change="save" />
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">Notifications</h2>
    <ul>
      <li>
        <label for="acquired">Quand un jeu est ajouté</label>
        <input id="acquired" v-model="draft.notify_acquired" type="checkbox" role="switch" @change="save" />
      </li>
      <li>
        <label for="action">Quand une action est requise</label>
        <input id="action" v-model="draft.notify_action" type="checkbox" role="switch" @change="save" />
      </li>
    </ul>
  </section>

  <section>
    <h2 class="section-title">À propos</h2>
    <p class="prose">
      razzia ajoute à vos comptes les jeux payants devenus gratuits à conserver. Il n’achète jamais rien. Une partie des
      offres est signalée par <a href="https://www.gamerpower.com/">GamerPower.com</a>.
    </p>
  </section>
</template>

<style scoped>
header p { margin-top: 0.4rem; }
section, header { max-width: 50rem; }
li { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1.4rem; min-height: 3.6rem; padding: 0.5rem 0; border-top: 1px solid var(--line); }
li > label { flex: 1; }
li > div { flex: 1; min-width: 9rem; text-wrap: balance; }

select { padding: 0.45rem 0.7rem; border: 1px solid var(--edge); border-radius: 8px; background: var(--bg); }

input[role="switch"] {
  appearance: none;
  flex: none;
  width: 2.7rem;
  height: 1.5rem;
  margin: 0;
  border: 1.5px solid var(--edge);
  border-radius: 1rem;
  cursor: pointer;
  transition: background 0.12s;
}
input[role="switch"]::before { content: ""; display: block; width: 0.9rem; height: 0.9rem; margin: calc(0.3rem - 1.5px); border-radius: 50%; background: var(--dim); transition: translate 0.12s, background 0.12s; }
input[role="switch"]:checked { border-color: var(--accent); background: var(--accent); }
input[role="switch"]:checked::before { translate: 1.2rem; background: var(--on-accent); }

@media (forced-colors: active) {
  input[role="switch"] { forced-color-adjust: none; border-color: ButtonText; background: Canvas; }
  input[role="switch"]::before { background: ButtonText; }
  input[role="switch"]:checked { border-color: Highlight; background: Highlight; }
  input[role="switch"]:checked::before { background: HighlightText; }
}
</style>
