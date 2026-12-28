<script setup lang="ts">
import { computed, nextTick, reactive, ref } from "vue";
import type { ApiError, AppSnapshot, StoreId } from "../contract/contract";
import { t } from "../i18n";
import type { Pose } from "../lib/mascot";
import Icon from "../lib/Icon.vue";
import { useSettings } from "../lib/settings";
import { apiErrorText, idleMemory, modeOf, STORES } from "../lib/text";
import Mascot from "../parts/Mascot.vue";
import EpicConsent from "../parts/EpicConsent.vue";
import LanguagePicker from "../parts/LanguagePicker.vue";
import ModePicker from "../parts/ModePicker.vue";
import Problem from "../parts/Problem.vue";
import Scene from "../parts/Scene.vue";
import SteamOptions from "../parts/SteamOptions.vue";
import Simulation from "../parts/Simulation.vue";
import Tray from "../parts/Tray.vue";
import { app, checkNow, login } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const STEPS = ["bienvenue", "principe", "gog", "epic", "steam", "horloge", "pret"] as const;
const PRINCIPLES = { search: "recherche", verify: "verification", add: "ajout" } as const satisfies Record<string, Pose>;
const ORDER: StoreId[] = ["gog", "epic", "steam"];

// La fenêtre peut être fermée en route : on reprend à la même étape, comptes déjà connectés.
const KEY = "razzia.tutoriel";
const replay = props.snapshot.settings.onboarding_done;
const saved = replay ? 0 : Number(localStorage.getItem(KEY));
const index = ref(STEPS[saved] ? saved : 0);
const step = computed(() => STEPS[index.value] ?? "bienvenue");

const main = ref<HTMLElement>();
async function go(to: number): Promise<void> {
  if (step.value === "steam") settleSteam();
  index.value = to;
  if (!replay) localStorage.setItem(KEY, String(to));
  app.problem = null;
  await nextTick();
  document.querySelector(".page")?.scrollTo(0, 0);
  main.value?.focus({ preventScroll: true });
}

const { draft, save } = useSettings(() => props.snapshot);

/** Boutique à connecter à cette étape. Steam seulement si l'ajout automatique a été accepté. */
const linking = computed((): StoreId | null => {
  if (step.value === "gog" || step.value === "epic") return step.value;
  return step.value === "steam" && draft.value.modes.steam === "auto" ? "steam" : null;
});
// Sans connexion, l'ajout automatique choisi ici ne tient pas : Steam revient à son réglage d'avant.
const before = props.snapshot.settings.modes.steam;
const reverted = ref(false);
function settleSteam(): boolean {
  if (before === "auto" || draft.value.modes.steam !== "auto" || connected("steam") || busy("steam")) return false;
  draft.value.modes.steam = before === "off" ? "off" : "notify";
  void save();
  return true;
}

async function leave(search: boolean): Promise<void> {
  settleSteam();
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
  const scenes: Record<(typeof STEPS)[number], [pose: Pose, says: string] | null> = {
    bienvenue: ["bienvenue", t("tour.welcome.say")],
    principe: null,
    gog: connected("gog") ? ["refuse_pub", t("tour.gog.say_done")] : ["cache_yeux", t("tour.gog.say")],
    epic: connected("epic") ? ["pret", t("tour.epic.say_done")] : ["connecte", t("tour.epic.say")],
    steam: draft.value.modes.steam !== "auto" ? ["previent", t("tour.steam.say")] : connected("steam") ? ["pret", t("tour.epic.say_done")] : ["cache_yeux", t("tour.gog.say")],
    horloge: ["horloge", t("tour.tray.say")],
    pret: ["pret", t("tour.ready.say")],
  };
  const found = scenes[step.value];
  return found && { pose: found[0], says: found[1] };
});
const busy = (store: StoreId): boolean => account(store)?.busy === true || app.pending.has(`login:${store}`);

// Gardé par boutique : la réponse peut arriver alors qu'on est déjà plus loin.
const failures = reactive<Partial<Record<StoreId, ApiError>>>({});
async function connect(store: StoreId): Promise<void> {
  if (busy(store)) return;
  delete failures[store];
  reverted.value = false;
  if (await login(store)) return;
  if (app.problem && app.problem !== "unchanged" && app.problem !== "unseen") failures[store] = app.problem;
  app.problem = null;
  if (store === "steam" && failures.steam === "closed_by_user") {
    delete failures.steam;
    reverted.value = settleSteam();
  }
}
function failureOf(store: StoreId): { what: string; todo: string } | null {
  const error = failures[store];
  if (!error) return null;
  if (error === "closed_by_user") return { what: t("tour.login.cancelled.what"), todo: t("tour.login.cancelled.todo") };
  return apiErrorText(error);
}

const joined = (store: StoreId): string => t(`tour.login.done.${modeOf(draft.value, store)}`);

function recap(store: StoreId): string {
  const mode = modeOf(props.snapshot.settings, store);
  if (mode === "off") return t("mode.off");
  if (store === "steam" && mode === "notify") return t("tour.ready.steam");
  return connected(store) ? `${t("accounts.connected")} · ${t(`mode.${mode}`)}` : t("tour.ready.missing");
}
</script>

<template>
  <div class="tour">
    <header>
      <p>{{ t("tour.step", { n: index + 1, total: STEPS.length }) }}</p>
      <div class="progress" aria-hidden="true"><i v-for="(name, i) in STEPS" :key="name" :class="{ done: i <= index }" /></div>
      <button v-if="replay || step !== 'pret'" class="plain" type="button" @click="leave(false)">
        {{ t(replay ? "tour.close" : "tour.skip") }}
      </button>
    </header>

    <main ref="main" tabindex="-1" aria-labelledby="step-title">
      <Problem />
      <div :key="step" class="step" :class="[step, { pictured: scene }]">
        <div v-if="scene" class="scene">
          <p class="bubble">{{ scene.says }}</p>
          <template v-if="step === 'horloge'">
            <Mascot :pose="scene.pose" />
            <Tray />
          </template>
          <Scene v-else :place="step === 'pret' ? 'ile' : 'sentier'" :pose="scene.pose" :near="index / STEPS.length" />
        </div>

        <section>
          <template v-if="step === 'bienvenue'">
            <h1 id="step-title" class="lead-title">{{ t("tour.welcome.title") }}</h1>
            <p class="pitch">{{ t("tour.welcome.text") }}</p>
            <LanguagePicker v-model="draft.language" class="speech" @update:model-value="save" />
            <Simulation v-if="snapshot.dry_run" />
          </template>

          <template v-else-if="step === 'principe'">
            <h1 id="step-title" class="lead-title">{{ t("tour.how.title") }}</h1>
            <ol>
              <li v-for="(pose, name, i) in PRINCIPLES" :key="name">
                <Mascot :pose="pose" />
                <h2 class="item-title">{{ i + 1 }}. {{ t(`tour.how.${name}`) }}</h2>
                <p class="dim">{{ t(`tour.how.${name}.text`) }}</p>
              </li>
            </ol>
            <p class="pitch">{{ t("tour.how.promise") }}</p>
          </template>

          <template v-else-if="linking">
            <h1 id="step-title" class="lead-title">
              {{ t(connected(linking) ? "tour.login.done" : "tour.login.title", { store: STORES[linking] }) }}
            </h1>
            <p v-if="connected(linking)" class="pitch good"><Icon name="check" />{{ joined(linking) }}</p>
            <template v-else>
              <p class="pitch">{{ t("tour.login.text", { store: STORES[linking] }) }}</p>
              <p class="promise">{{ t("tour.login.promise") }}</p>
            </template>
            <p v-if="step === 'gog'" class="dim prose">{{ t("tour.gog.note") }}</p>
            <template v-else-if="step === 'epic'">
              <EpicConsent class="prose" />
              <ModePicker v-model="draft.modes.epic" store="epic" aria-describedby="epic-consent" @update:model-value="save" />
            </template>
            <div v-else class="steam-options"><SteamOptions :draft="draft" @save="save" /></div>
            <div class="live" role="status">
              <p v-if="busy(linking)"><Icon name="spin" />{{ t("tour.login.waiting", { store: STORES[linking] }) }}</p>
              <p v-else-if="failureOf(linking)" class="prose">
                <Icon name="alert" /><span><strong>{{ t("sentence", { text: failureOf(linking)?.what ?? "" }) }}</strong> {{ failureOf(linking)?.todo }}</span>
              </p>
            </div>
          </template>

          <template v-else-if="step === 'steam'">
            <h1 id="step-title" class="lead-title">{{ t("tour.steam.title") }}</h1>
            <p class="pitch">{{ t("tour.steam.text") }}</p>
            <p class="dim prose">{{ t("tour.steam.note") }}</p>
            <div class="steam-options"><SteamOptions :draft="draft" @save="save" /></div>
            <div class="live" role="status"><p v-if="reverted">{{ t("tour.steam.cancelled", { notify: t("mode.notify") }) }}</p></div>
          </template>

          <template v-else-if="step === 'horloge'">
            <h1 id="step-title" class="lead-title">{{ t("tour.tray.title") }}</h1>
            <p class="pitch">{{ t("tour.tray.text") }}</p>
            <ul class="choices">
              <li>
                <div>
                  <label for="t-autostart">{{ t("settings.autostart") }}</label>
                  <p id="t-autostart-note" class="dim small">{{ t("settings.autostart.note", { memory: idleMemory() }) }}</p>
                </div>
                <input id="t-autostart" v-model="draft.autostart" type="checkbox" role="switch" aria-describedby="t-autostart-note" @change="save" />
              </li>
              <li>
                <label for="t-acquired">{{ t("tour.tray.notify_acquired") }}</label>
                <input id="t-acquired" v-model="draft.notify_acquired" type="checkbox" role="switch" @change="save" />
              </li>
              <li>
                <label for="t-action">{{ t("tour.tray.notify_action") }}</label>
                <input id="t-action" v-model="draft.notify_action" type="checkbox" role="switch" @change="save" />
              </li>
            </ul>
          </template>

          <template v-else>
            <h1 id="step-title" class="lead-title">{{ t("tour.ready.title") }}</h1>
            <dl>
              <div v-for="store in ORDER" :key="store">
                <dt>{{ STORES[store] }}</dt>
                <dd><Icon v-if="connected(store) || (store === 'steam' && snapshot.settings.modes.steam === 'notify')" name="check" />{{ recap(store) }}</dd>
              </div>
            </dl>
            <p class="dim prose">{{ t("tour.ready.note") }}</p>
          </template>

          <div class="buttons">
            <template v-if="linking && !connected(linking)">
              <button class="go" type="button" :aria-disabled="busy(linking)" @click="connect(linking)">
                <template v-if="busy(linking)">{{ t("button.window_open") }}</template>
                <template v-else>{{ t(failureOf(linking) ? "button.retry" : "button.login") }}<Icon name="open" /></template>
              </button>
              <button class="quiet" type="button" @click="go(index + 1)">{{ t("tour.later") }}</button>
            </template>
            <button
              v-else-if="step === 'pret'"
              key="last"
              class="go"
              type="button"
              :aria-disabled="app.pending.has('settings')"
              @click="leave(true)"
            >
              {{ t(replay ? "tour.search" : "tour.search_first") }}
            </button>
            <button v-else key="next" class="go" type="button" @click="go(index + 1)">
              {{ t(step === "bienvenue" ? "tour.start" : "tour.next") }}
            </button>
            <button v-if="index > 0" class="plain" type="button" @click="go(index - 1)">{{ t("tour.back") }}</button>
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
.progress { display: flex; flex: 1; gap: 0.35rem; max-width: 22rem; margin-inline-end: auto; }
.progress i { flex: 1; height: 0.28rem; border-radius: 1rem; background: var(--lift-2); transition: background 0.2s; }
.progress .done { background: var(--accent); }

main { display: flex; flex-direction: column; justify-content: safe center; gap: 1.4rem; padding: 1rem 0; }
.step { display: grid; align-items: center; gap: clamp(2rem, 5vw, 5rem); animation: arrive 0.24s ease-out; }
.step.pictured { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: clamp(1.4rem, 3.5vw, 5rem); }
.step:not(.pictured) section { width: min(46rem, 100%); margin: 0 auto; }
@keyframes arrive { from { opacity: 0; translate: calc(14px * var(--forward)) 0; } }
.scene { display: grid; justify-items: center; width: min(100%, 36rem); justify-self: end; }
.scene-room { width: 100%; aspect-ratio: 460 / 400; max-height: 60vh; }
.bubble { position: relative; z-index: 1; margin-block-end: -0.6rem; padding: 0.7rem 1.1rem; border-radius: 1.1rem; background: #f6ead2; color: #26304a; font-weight: 600; text-align: center; text-wrap: balance; }
.bubble::after { content: ""; position: absolute; top: calc(100% - 1px); left: 50%; border: 0.55rem solid transparent; border-top-color: #f6ead2; border-bottom: 0; }
/* Sur le sentier, le raton est décalé vers le texte. */
.pictured:not(.pret, .horloge) .bubble { margin-inline-start: 26%; }
.horloge .bubble { margin-block-end: 1rem; }
.horloge .scene { width: min(100%, 25rem); }
.horloge .mascot { --forward: 1; width: 62%; height: auto; margin-bottom: -0.5rem; }

.pitch { max-width: 42ch; margin-top: 1rem; font-size: 1.2rem; text-wrap: pretty; }
.prose { margin-top: 0.9rem; }
.modes { margin-top: 0.9rem; }
.speech { justify-content: flex-start; margin-top: 1.3rem; }
.promise { margin-top: 1.1rem; padding-inline-start: 1rem; border-inline-start: 2px solid var(--accent); font-weight: 600; }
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

.steam-options { max-width: 34rem; margin-top: 1.1rem; }
.choices { max-width: 30rem; margin-top: 1.3rem; }
.choices li { display: flex; align-items: center; gap: 1rem; min-height: 3rem; border-top: 1px solid var(--line); }
.choices li:last-child { border-bottom: 1px solid var(--line); }
.choices li > :first-child { flex: 1; padding-block: 0.5rem; }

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
