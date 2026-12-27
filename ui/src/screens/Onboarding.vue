<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import raccoon from "../assets/raton.webp";
import type { AppSnapshot, StoreId } from "../contract/contract";
import Icon from "../lib/Icon.vue";
import { modeOf, STORES } from "../lib/text";
import Problem from "../parts/Problem.vue";
import Simulation from "../parts/Simulation.vue";
import { app, login, saveSettings } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const STEPS = ["welcome", "epic", "gog", "steam", "end"] as const;
const STORE_IDS = Object.keys(STORES) as StoreId[];
const index = ref(0);
const step = computed(() => STEPS[index.value] ?? "end");
const main = ref<HTMLElement>();

const TEXTS = {
  epic: {
    what: "razzia ajoute à votre compte chaque jeu offert par Epic.",
    note: "Il accepte pour vous la renonciation au droit de rétractation, seulement sur les jeux à 0\u00a0€. Si Epic demande une vérification anti-robot, il vous prévient.",
  },
  gog: {
    what: "razzia ajoute à votre compte chaque jeu offert par GOG.",
    note: "Réclamer un cadeau vous abonne au marketing de GOG. razzia vous en désabonne aussitôt.",
  },
};

const account = (store: StoreId) => props.snapshot.accounts.find((a) => a.store === store);
const connected = (store: StoreId): boolean => account(store)?.state === "connected";
const busy = (store: StoreId): boolean => account(store)?.busy === true || app.pending.has(`login:${store}`);

async function go(by: 1 | -1): Promise<void> {
  index.value += by;
  app.problem = null;
  await nextTick();
  scrollTo(0, 0);
  main.value?.focus({ preventScroll: true });
}

function recap(store: StoreId): string {
  if (store === "steam") return "razzia vous prévient, vous ajoutez le jeu";
  return connected(store) ? "Connecté, ajout automatique" : "Plus tard, depuis l’écran Comptes";
}

function finish(): void {
  const { settings } = props.snapshot;
  const modes = { ...settings.modes, steam: modeOf(settings, "steam") };
  void saveSettings({ ...settings, modes, onboarding_done: true });
}
</script>

<template>
  <main v-if="step === 'welcome'" ref="main" class="hello" tabindex="-1">
    <img :src="raccoon" width="640" height="640" alt="" />
    <div>
      <h1 class="lead-title">Bienvenue dans razzia</h1>
      <p class="pitch">
        Des jeux payants sont parfois offerts pendant quelques jours. razzia les repère et les ajoute à vos comptes, sans jamais
        rien acheter.
      </p>
      <Simulation v-if="snapshot.dry_run" />
      <button class="go" type="button" @click="go(1)">Commencer</button>
    </div>
  </main>

  <div v-else class="split">
    <header class="side">
      <p class="brand">razzia</p>
      <Simulation v-if="snapshot.dry_run" />
      <ol aria-label="Étapes">
        <li v-for="(store, i) in STORE_IDS" :key="store" :aria-current="step === store ? 'step' : undefined">
          <span class="lead-title">{{ STORES[store].name }}</span>
          <span v-if="index > i + 1 || connected(store)" class="dim small">
            {{ store === "steam" ? "Notification seule" : connected(store) ? "Connecté" : "Plus tard" }}
          </span>
        </li>
      </ol>
      <img class="mascot" :src="raccoon" width="640" height="640" alt="" />
    </header>

    <main ref="main" class="stage" tabindex="-1">
      <Problem />

      <section v-if="step === 'epic' || step === 'gog'" :key="step" class="step">
        <h1 class="screen-title">{{ connected(step) ? `${STORES[step].name} est connecté` : `Connecter ${STORES[step].name}` }}</h1>
        <p class="pitch">{{ TEXTS[step].what }}</p>
        <p class="dim prose">{{ TEXTS[step].note }}</p>
        <p v-if="!connected(step)" class="promise prose">
          Une fenêtre de la vraie boutique {{ STORES[step].name }} va s’ouvrir. razzia ne voit jamais votre mot de passe.
        </p>
        <div class="buttons">
          <button v-if="connected(step)" key="next" class="go" type="button" @click="go(1)">Continuer</button>
          <template v-else>
            <button class="go" type="button" :aria-disabled="busy(step)" @click="busy(step) || login(step)">
              <template v-if="busy(step)">Fenêtre ouverte</template>
              <template v-else>Se connecter<Icon name="open" /></template>
            </button>
            <button class="quiet" type="button" @click="go(1)">Plus tard</button>
          </template>
          <button class="back" type="button" @click="go(-1)">Retour</button>
        </div>
      </section>

      <section v-else-if="step === 'steam'" key="steam" class="step">
        <h1 class="screen-title">Steam, sans connexion</h1>
        <p class="pitch">razzia vous prévient quand un jeu est offert sur Steam, et vous l’ajoutez vous-même.</p>
        <p class="dim prose">Les conditions de Steam interdisent l’automatisation. Il n’y a rien à connecter.</p>
        <div class="buttons">
          <button class="go" type="button" @click="go(1)">Continuer</button>
          <button class="back" type="button" @click="go(-1)">Retour</button>
        </div>
      </section>

      <section v-else key="end" class="step">
        <h1 class="screen-title">Tout est prêt</h1>
        <dl>
          <div v-for="store in STORE_IDS" :key="store">
            <dt>{{ STORES[store].name }}</dt>
            <dd><Icon v-if="store === 'steam' || connected(store)" name="check" />{{ recap(store) }}</dd>
          </div>
        </dl>
        <p class="dim prose">razzia reste ensuite près de l’horloge de Windows. Tout se change dans Comptes et Réglages.</p>
        <div class="buttons">
          <button class="go" type="button" :aria-disabled="app.pending.has('settings')" @click="finish">Ouvrir razzia</button>
          <button class="back" type="button" @click="go(-1)">Retour</button>
        </div>
      </section>
    </main>
  </div>
</template>

<style scoped>
.hello {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  align-content: center;
  justify-content: center;
  gap: 2rem clamp(2.4rem, 5vw, 6rem);
  min-height: 100vh;
  padding: 2rem;
}
.hello img { width: clamp(16rem, 30vw, 28rem); height: auto; border-radius: 17%; }
.hello div { width: min(29rem, 100%); }
.pitch { max-width: 40ch; margin-top: 0.9rem; font-size: 1.2rem; text-wrap: pretty; }
.hello .go { margin-top: 1.8rem; }
.hello .simulation { margin-top: 1.4rem; }

ol { display: grid; gap: 1.1rem; margin: auto 0; padding: 0; list-style: none; }
ol li { display: grid; color: var(--dim); }
ol li .lead-title { opacity: 0.8; }
ol li[aria-current] { color: var(--text); }
ol li[aria-current] .lead-title { opacity: 1; }
.mascot { width: 5.4rem; height: auto; border-radius: 17%; }

.step { max-width: 46rem; animation: arrive 0.22s ease-out; }
@keyframes arrive { from { opacity: 0; translate: 0 10px; } }
.step .prose { margin-top: 0.8rem; }
.promise { padding-left: 1rem; border-left: 2px solid var(--accent); }
.step .promise { margin-top: 1.5rem; }
.buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 0.7rem; margin-top: 1.8rem; }
.buttons .quiet { padding: 0.7rem 1.3rem; font-size: 1.07rem; }
.back { margin-left: 0.4rem; padding: 0.5rem 0.7rem; border: 0; border-radius: 8px; background: none; color: var(--dim); }
.back:hover { color: var(--text); }

dl { max-width: 38rem; margin: 1.4rem 0; }
dl div { display: grid; grid-template-columns: 7rem 1fr; padding: 0.8rem 0; border-top: 1px solid var(--line); }
dl div:last-child { border-bottom: 1px solid var(--line); }
dt { font-weight: 600; }
dd { display: flex; align-items: center; gap: 0.5rem; }
dd .icon { color: var(--accent); }
</style>
