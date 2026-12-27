<script setup lang="ts">
import { computed, ref } from "vue";
import type { AccountView, AppSnapshot, StoreId } from "../contract/contract";
import Icon from "../lib/Icon.vue";
import { STORES } from "../lib/text";
import ModePicker from "../parts/ModePicker.vue";
import Problem from "../parts/Problem.vue";
import Simulation from "../parts/Simulation.vue";
import { app, login, saveSettings } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const NOTES: Record<StoreId, string> = {
  epic: "Chaque jeu offert est ajouté à votre compte. razzia accepte pour vous la renonciation au droit de rétractation, seulement sur les jeux à 0 €. Si Epic demande une vérification anti-robot, il vous prévient.",
  gog: "Réclamer un cadeau abonne votre compte au marketing de GOG. razzia vous en désabonne aussitôt.",
  steam: "Les conditions de Steam interdisent l’automatisation. Vous choisissez ce que razzia fait :",
};

const steam = ref(props.snapshot.settings.modes.steam);
const none = computed(() => props.snapshot.accounts.every((a) => a.state !== "connected"));
const busy = (account: AccountView): boolean => account.busy || app.pending.has(`login:${account.store}`);

function finish(): void {
  const { settings } = props.snapshot;
  void saveSettings({ ...settings, modes: { ...settings.modes, steam: steam.value }, onboarding_done: true });
}
</script>

<template>
  <div class="split">
    <header class="side">
      <p class="brand">razzia</p>
      <Simulation v-if="snapshot.dry_run" />
      <div class="welcome">
        <h1 class="lead-title">Les jeux offerts, sans y penser</h1>
        <p class="dim">
          Connectez les boutiques que vous utilisez, elles sont toutes facultatives. razzia y ajoute les jeux payants devenus
          gratuits, et n’achète jamais rien.
        </p>
      </div>
      <p class="dim small">Vous vous connectez sur la vraie page de chaque boutique. razzia ne voit ni votre mot de passe ni vos codes.</p>
    </header>

    <main class="stage" tabindex="-1">
      <Problem />
      <ul>
        <li v-for="account in snapshot.accounts" :key="account.store">
          <div>
            <h2 class="screen-title">{{ STORES[account.store].name }}</h2>
            <p class="note">{{ NOTES[account.store] }}</p>
            <ModePicker v-if="account.store === 'steam'" v-model="steam" store="steam" />
          </div>
          <p v-if="account.state === 'connected'" class="connected"><Icon name="check" />Connecté</p>
          <button v-else class="quiet" type="button" :aria-disabled="busy(account)" @click="busy(account) || login(account.store)">
            {{ busy(account) ? "Fenêtre ouverte" : "Se connecter" }}<span class="sr"> à {{ STORES[account.store].name }}</span>
          </button>
        </li>
      </ul>
      <div class="end">
        <button class="go" type="button" :aria-disabled="app.pending.has('settings')" @click="finish">
          {{ none ? "Continuer sans compte" : "Commencer" }}
        </button>
        <p class="dim small">Tout se change plus tard, dans Comptes et Réglages.</p>
      </div>
    </main>
  </div>
</template>

<style scoped>
.welcome { margin-block: auto; }
.welcome p { margin-top: 0.9rem; text-wrap: pretty; }
.side > .small { text-wrap: pretty; padding-bottom: 0.5rem; }
ul { max-width: 54rem; }
li { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 0.4rem 2rem; align-items: start; padding: 1.4rem 0; border-top: 1px solid var(--line); }
li:first-child { border-top: 0; padding-top: 0; }
.note { max-width: 56ch; margin-top: 0.3rem; text-wrap: pretty; }
.modes { margin-top: 0.8rem; }
li .quiet { min-width: 9rem; }
.connected { display: flex; align-items: center; gap: 0.5rem; padding: 0.5rem 0; }
.connected .icon { color: var(--accent); }
.end { display: flex; flex-wrap: wrap; align-items: center; gap: 0.8rem 1.4rem; }
</style>
