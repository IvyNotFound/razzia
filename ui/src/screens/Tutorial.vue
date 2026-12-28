<script setup lang="ts">
import { computed, nextTick, reactive, ref } from "vue";
import type { ApiError, AppSnapshot, StoreId } from "../contract/contract";
import type { Pose } from "../lib/mascot";
import Icon from "../lib/Icon.vue";
import { useSettings } from "../lib/settings";
import { apiErrorText, modeOf, MODES, STORES } from "../lib/text";
import Mascot from "../parts/Mascot.vue";
import EpicConsent from "../parts/EpicConsent.vue";
import ModePicker from "../parts/ModePicker.vue";
import Problem from "../parts/Problem.vue";
import Simulation from "../parts/Simulation.vue";
import Tray from "../parts/Tray.vue";
import { app, checkNow, login } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const files = import.meta.glob<string>("../assets/tutoriel/*.webp", { eager: true, query: "?url", import: "default" });

const STEPS = ["bienvenue", "principe", "gog", "epic", "steam", "horloge", "pret"] as const;
const PRINCIPLES: { name: Pose; what: string; how: string }[] = [
  { name: "recherche", what: "Il cherche", how: "Il fait régulièrement le tour des boutiques pour vous." },
  { name: "verification", what: "Il vérifie", how: "Le prix doit être de 0\u00a0€. Au moindre doute, il s’arrête." },
  { name: "ajout", what: "Il ajoute", how: "Le jeu rejoint votre compte, et il est à vous pour de bon." },
];
const GOG_NOTE = "Recevoir un cadeau vous abonne aux e-mails de GOG. razzia vous désabonne aussitôt.";
const ORDER: StoreId[] = ["gog", "epic", "steam"];

// La fenêtre peut être fermée en route : on reprend à la même étape, comptes déjà connectés.
const KEY = "razzia.tutoriel";
const replay = props.snapshot.settings.onboarding_done;
const saved = replay ? 0 : Number(localStorage.getItem(KEY));
const index = ref(STEPS[saved] ? saved : 0);
const step = computed(() => STEPS[index.value] ?? "bienvenue");

const main = ref<HTMLElement>();
async function go(to: number): Promise<void> {
  index.value = to;
  if (!replay) localStorage.setItem(KEY, String(to));
  app.problem = null;
  await nextTick();
  document.querySelector(".page")?.scrollTo(0, 0);
  main.value?.focus({ preventScroll: true });
}

const { draft, save } = useSettings(() => props.snapshot);

async function leave(search: boolean): Promise<void> {
  if (!replay) {
    draft.value.onboarding_done = true;
    if (!(await save())) return;
    localStorage.removeItem(KEY);
  }
  app.tour = false;
  location.hash = "#/accueil";
  if (search) void checkNow();
}

const account = (store: StoreId) => props.snapshot.accounts.find((a) => a.store === store);
const connected = (store: StoreId): boolean => account(store)?.state === "connected";
/** Le raton et ce qu'il dit à cette étape. */
const scene = computed(() => {
  const scenes: Record<(typeof STEPS)[number], [pose: string, says: string] | null> = {
    bienvenue: ["bienvenue", "Bonjour, moi c’est razzia !"],
    principe: null,
    gog: connected("gog") ? ["refuse_pub", "Et la pub, à la poubelle !"] : ["cache_yeux", "Votre mot de passe ? Je ne regarde pas !"],
    epic: connected("epic") ? ["pret", "Super, c’est ouvert !"] : ["connecte", "Il me manque encore cette clé."],
    steam: ["previent", "Je sonne, vous cliquez."],
    horloge: ["horloge", "Je suis juste là, en bas."],
    pret: ["pret", "On y va ?"],
  };
  const found = scenes[step.value];
  return found && { src: files[`../assets/tutoriel/${found[0]}.webp`], says: found[1] };
});
const busy = (store: StoreId): boolean => account(store)?.busy === true || app.pending.has(`login:${store}`);

// Gardé par boutique : la réponse peut arriver alors qu'on est déjà plus loin.
const failures = reactive<Partial<Record<StoreId, ApiError>>>({});
async function connect(store: StoreId): Promise<void> {
  if (busy(store)) return;
  delete failures[store];
  if (await login(store)) return;
  if (app.problem && app.problem !== "unchanged" && app.problem !== "unseen") failures[store] = app.problem;
  app.problem = null;
}
function failureOf(store: StoreId): { what: string; todo: string } | null {
  const error = failures[store];
  if (!error) return null;
  if (error === "closed_by_user")
    return { what: "Connexion annulée", todo: "Rien de grave : recommencez, ou passez à la suite." };
  return apiErrorText(error);
}

function joined(store: StoreId): string {
  const mode = modeOf(draft.value, store);
  if (mode === "auto") return "Parfait, ses jeux offerts iront sur votre compte.";
  return mode === "notify" ? "Parfait, razzia vous préviendra de ses jeux offerts." : "Connecté, mais razzia n’y cherche aucun jeu.";
}

function recap(store: StoreId): string {
  const mode = modeOf(props.snapshot.settings, store);
  if (mode === "off") return "Désactivée";
  if (store === "steam") return "razzia vous prévient, vous ajoutez le jeu";
  return connected(store) ? `Connecté, ${mode === "auto" ? "ajout automatique" : MODES[mode].toLowerCase()}` : "Pas encore connecté, à faire dans Comptes";
}
</script>

<template>
  <div class="tour">
    <header>
      <p>{{ index + 1 }} sur {{ STEPS.length }}</p>
      <div class="progress" aria-hidden="true"><i v-for="(name, i) in STEPS" :key="name" :class="{ done: i <= index }" /></div>
      <button v-if="replay || step !== 'pret'" class="plain" type="button" @click="leave(false)">
        {{ replay ? "Fermer le tutoriel" : "Passer le tutoriel" }}
      </button>
    </header>

    <main ref="main" tabindex="-1" aria-labelledby="step-title">
      <Problem />
      <div :key="step" class="step" :class="[step, { pictured: scene }]">
        <div v-if="scene" class="scene">
          <p class="bubble">{{ scene.says }}</p>
          <img :key="scene.src" :src="scene.src" width="640" height="640" alt="" />
          <Tray v-if="step === 'horloge'" />
        </div>

        <section>
          <template v-if="step === 'bienvenue'">
            <h1 id="step-title" class="lead-title">Les jeux offerts, sans y penser</h1>
            <p class="pitch">Des jeux payants sont souvent offerts pendant quelques jours. razzia les attrape pour vous et les ajoute à vos comptes.</p>
            <Simulation v-if="snapshot.dry_run" />
          </template>

          <template v-else-if="step === 'principe'">
            <h1 id="step-title" class="lead-title">Comment ça marche</h1>
            <ol>
              <li v-for="(item, i) in PRINCIPLES" :key="item.name">
                <Mascot :pose="item.name" />
                <h2 class="item-title">{{ i + 1 }}. {{ item.what }}</h2>
                <p class="dim">{{ item.how }}</p>
              </li>
            </ol>
            <p class="pitch">razzia n’achète jamais rien et ne touche à aucun moyen de paiement.</p>
          </template>

          <template v-else-if="step === 'gog' || step === 'epic'">
            <h1 id="step-title" class="lead-title">
              {{ connected(step) ? `${STORES[step].name} est connecté` : `Connectez ${STORES[step].name}` }}
            </h1>
            <p v-if="connected(step)" class="pitch good"><Icon name="check" />{{ joined(step) }}</p>
            <template v-else>
              <p class="pitch">Au clic, la vraie page {{ STORES[step].from }} s’ouvre dans une fenêtre. Vous vous y connectez comme d’habitude.</p>
              <p class="promise">razzia ne voit jamais votre mot de passe.</p>
            </template>
            <p v-if="step === 'gog'" class="dim prose">{{ GOG_NOTE }}</p>
            <template v-else>
              <EpicConsent class="prose" />
              <ModePicker v-model="draft.modes.epic" store="epic" aria-describedby="epic-consent" @update:model-value="save" />
            </template>
            <div class="live" role="status">
              <p v-if="busy(step)"><Icon name="spin" />Terminez dans la fenêtre {{ STORES[step].from }}, je vous attends.</p>
              <p v-else-if="failureOf(step)" class="prose">
                <Icon name="alert" /><span><strong>{{ failureOf(step)?.what }}.</strong> {{ failureOf(step)?.todo }}</span>
              </p>
            </div>
          </template>

          <template v-else-if="step === 'steam'">
            <h1 id="step-title" class="lead-title">Steam, c’est vous qui cliquez</h1>
            <p class="pitch">Quand un jeu est offert sur Steam, razzia vous prévient. Vous l’ajoutez vous-même sur la page du jeu.</p>
            <p class="dim prose">Steam interdit l’ajout automatique, il n’y a donc rien à connecter.</p>
          </template>

          <template v-else-if="step === 'horloge'">
            <h1 id="step-title" class="lead-title">Il dort près de l’horloge</h1>
            <p class="pitch">Fermez la fenêtre, razzia continue. Pour le retrouver, cliquez sur la petite flèche en bas à droite de l’écran.</p>
            <ul class="choices">
              <li>
                <label for="t-autostart">Démarrer avec Windows</label>
                <input id="t-autostart" v-model="draft.autostart" type="checkbox" role="switch" @change="save" />
              </li>
              <li>
                <label for="t-acquired">Me prévenir quand un jeu est ajouté</label>
                <input id="t-acquired" v-model="draft.notify_acquired" type="checkbox" role="switch" @change="save" />
              </li>
              <li>
                <label for="t-action">Me prévenir quand je dois agir</label>
                <input id="t-action" v-model="draft.notify_action" type="checkbox" role="switch" @change="save" />
              </li>
            </ul>
          </template>

          <template v-else>
            <h1 id="step-title" class="lead-title">C’est prêt</h1>
            <dl>
              <div v-for="store in ORDER" :key="store">
                <dt>{{ STORES[store].name }}</dt>
                <dd><Icon v-if="store === 'steam' || connected(store)" name="check" />{{ recap(store) }}</dd>
              </div>
            </dl>
            <p class="dim prose">Tout se change dans Comptes et Réglages, où vous pouvez aussi revoir ce tutoriel.</p>
          </template>

          <div class="buttons">
            <template v-if="(step === 'gog' || step === 'epic') && !connected(step)">
              <button class="go" type="button" :aria-disabled="busy(step)" @click="connect(step)">
                <template v-if="busy(step)">Fenêtre ouverte</template>
                <template v-else>{{ failureOf(step) ? "Réessayer" : "Se connecter" }}<Icon name="open" /></template>
              </button>
              <button class="quiet" type="button" @click="go(index + 1)">Plus tard</button>
            </template>
            <button
              v-else-if="step === 'pret'"
              key="last"
              class="go"
              type="button"
              :aria-disabled="app.pending.has('settings')"
              @click="leave(true)"
            >
              {{ replay ? "Lancer une recherche" : "Lancer la première recherche" }}
            </button>
            <button v-else key="next" class="go" type="button" @click="go(index + 1)">
              {{ step === "bienvenue" ? "Commencer" : "Continuer" }}
            </button>
            <button v-if="index > 0" class="plain" type="button" @click="go(index - 1)">Retour</button>
          </div>
        </section>
      </div>
    </main>
  </div>
</template>

<style scoped>
.tour { display: grid; grid-template-rows: auto 1fr; max-width: 84rem; min-height: var(--page); margin: 0 auto; padding: 1.2rem clamp(1.8rem, 4vw, 4rem) 1.6rem; }
header { display: flex; align-items: center; gap: 1.2rem; min-height: 2.6rem; }
header p { font-variant-numeric: tabular-nums; }
.progress { display: flex; flex: 1; gap: 0.35rem; max-width: 22rem; margin-right: auto; }
.progress i { flex: 1; height: 0.28rem; border-radius: 1rem; background: var(--lift-2); transition: background 0.2s; }
.progress .done { background: var(--accent); }

main { display: flex; flex-direction: column; justify-content: safe center; gap: 1.4rem; padding: 1rem 0; }
.step { display: grid; align-items: center; gap: clamp(2rem, 5vw, 5rem); animation: arrive 0.24s ease-out; }
.step.pictured { grid-template-columns: minmax(0, 5fr) minmax(0, 7fr); }
.step:not(.pictured) section { width: min(46rem, 100%); margin: 0 auto; }
@keyframes arrive { from { opacity: 0; translate: 14px 0; } }
.scene { display: grid; justify-items: center; width: min(100%, 25rem); justify-self: end; }
.scene img { width: 100%; height: auto; max-height: 52vh; object-fit: contain; animation: arrive 0.24s ease-out; }
.bubble { position: relative; margin-bottom: 1rem; padding: 0.7rem 1.1rem; border-radius: 1.1rem; background: #f6ead2; color: #26304a; font-weight: 600; text-align: center; text-wrap: balance; }
.bubble::after { content: ""; position: absolute; top: calc(100% - 1px); left: 50%; border: 0.55rem solid transparent; border-top-color: #f6ead2; border-bottom: 0; }
.horloge .scene img { width: 62%; margin-bottom: -0.5rem; }

.pitch { max-width: 42ch; margin-top: 1rem; font-size: 1.2rem; text-wrap: pretty; }
.prose { margin-top: 0.9rem; }
.modes { margin-top: 0.9rem; }
.promise { margin-top: 1.1rem; padding-left: 1rem; border-left: 2px solid var(--accent); font-weight: 600; }
.good, .live p { display: flex; gap: 0.6rem; }
.good .icon, .live .icon { flex: none; margin-top: 0.2em; }
.good .icon, .live .spin { color: var(--accent); }
.live p { margin-top: 1.1rem; }
strong { font-weight: 600; }
.simulation { max-width: 30rem; margin-top: 1.3rem; }

ol { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 1.6rem; margin: 1.6rem 0 1.4rem; padding: 0; list-style: none; }
ol .mascot { width: 100%; max-width: 13rem; height: auto; margin-bottom: 0.7rem; }
ol h2 { font-size: 1.2rem; }
ol p { margin-top: 0.25rem; text-wrap: pretty; }

.choices { max-width: 30rem; margin-top: 1.3rem; }
.choices li { display: flex; align-items: center; gap: 1rem; min-height: 3rem; border-top: 1px solid var(--line); }
.choices li:last-child { border-bottom: 1px solid var(--line); }
.choices label { flex: 1; }

dl { max-width: 34rem; margin: 1.4rem 0; }
dl div { display: grid; grid-template-columns: 5.5rem 1fr; padding: 0.75rem 0; border-top: 1px solid var(--line); }
dl div:last-child { border-bottom: 1px solid var(--line); }
dt { font-weight: 600; }
dd { display: flex; align-items: center; gap: 0.5rem; }
dd .icon { color: var(--accent); }

.buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 0.7rem; margin-top: 1.8rem; }
.buttons .quiet { padding: 0.7rem 1.3rem; font-size: 1.07rem; }

@media (max-width: 700px) {
  .step.pictured, ol { grid-template-columns: minmax(0, 1fr); }
  .scene { width: 13rem; justify-self: start; }
}
</style>
