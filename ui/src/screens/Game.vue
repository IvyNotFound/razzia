<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import type { AppSnapshot, OfferView } from "../contract/contract";
import { language, languageName, t } from "../i18n";
import { matchLanguage } from "../i18n/list";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { followFocus } from "../lib/focus";
import { act, visit, waiting } from "../lib/task";
import { apiErrorText, canRetry, failureText, money, needsUser, opensInClient, statusText, STORES, taskText, titleOf } from "../lib/text";
import { dayAndTime, dayOnly, fullDate, remaining } from "../lib/time";
import DlcNote from "../parts/DlcNote.vue";
import HideButton from "../parts/HideButton.vue";
import OwnedButton from "../parts/OwnedButton.vue";
import Problem from "../parts/Problem.vue";
import UndoButton from "../parts/UndoButton.vue";
import Story from "../parts/Story.vue";
import TrailerPlayer from "../parts/TrailerPlayer.vue";
import { closeGame } from "../router";
import { app, details, history, loadDetails, loadHistory } from "../store";

const props = defineProps<{ id: string; snapshot: AppSnapshot }>();

// Ce que razzia sait déjà s'affiche tout de suite.
const upcoming = computed(() => props.snapshot.upcoming.find((o) => o.id === props.id));
// Masquée d'ici, l'offre garde sa fiche le temps qu'elle se ferme.
let seen: OfferView | undefined;
const offer = computed(() => {
  const found = upcoming.value ?? props.snapshot.current.find((o) => o.id === props.id);
  return found ? (seen = found) : app.hidden?.id === props.id ? seen : undefined;
});
const item = computed(() => history.value?.items.find((i) => i.id === props.id));
/** Dans l'historique, et plus rien à finir pour lui. */
const acquired = computed(() => {
  const o = offer.value;
  return !o || ["acquired", "already_owned"].includes(o.state) || o.action === "marketing_opt_out" ? item.value : undefined;
});
const known = computed(() => offer.value ?? item.value);
const title = computed(() => (offer.value ? titleOf(offer.value) : (item.value?.title ?? "")));

const task = computed(() => (offer.value && !upcoming.value && needsUser(offer.value, props.snapshot) ? taskText(offer.value, props.snapshot) : null));
const failure = computed(() => (offer.value?.failure ? failureText(offer.value.failure, offer.value.store) : null));
const busy = computed(() => (offer.value ? waiting(offer.value, props.snapshot) : false) || app.pending.has(`open:${props.id}`));
function open(): void {
  if (busy.value) return;
  if (task.value && offer.value) act(offer.value, props.snapshot);
  else if (known.value) visit(props.id, known.value.store, inClient.value, props.snapshot);
}

const inClient = computed(
  () => known.value !== undefined && opensInClient({ store: known.value.store, kind: known.value.kind, offer: offer.value, upcoming: upcoming.value !== undefined }, props.snapshot),
);

/** L'état du jeu en une ligne. */
const status = computed(() => {
  if (acquired.value) return { icon: "check" as const, text: `${t("status.acquired")} · ${fullDate(acquired.value.acquired_at)}` };
  if (!offer.value || upcoming.value || task.value || failure.value) return null;
  return statusText(offer.value, props.snapshot);
});
const when = computed(() => {
  const o = offer.value;
  if (!o) return "";
  if (upcoming.value) return o.starts_at ? t("offer.starts", { when: dayAndTime(o.starts_at, app.now) }) : t("offer.start_unknown");
  if (!o.ends_at) return item.value ? "" : t("offer.end_unknown");
  return Date.parse(o.ends_at) > app.now ? t("offer.left", { left: remaining(o.ends_at, app.now) ?? "" }) : t("offer.ended");
});
const price = computed(() => {
  const paid = known.value?.original_price;
  if (!paid) return "";
  return acquired.value ? t("note.saved", { amount: money(paid) }) : t("game.price", { amount: money(paid) });
});

// Le reste vient de la boutique.
watch(
  () => [props.id, details.has(props.id), known.value !== undefined] as const,
  ([id, here, exists]) => {
    if (exists && !here) void loadDetails(id);
  },
  { immediate: true },
);
const sheet = computed(() => {
  const found = details.get(props.id);
  return typeof found === "object" ? found : null;
});
const error = computed(() => {
  const found = details.get(props.id);
  if (typeof found !== "string") return null;
  return found === "offline" ? apiErrorText(found) : { what: t("game.error"), todo: "" };
});
const story = computed(() => sheet.value?.description?.trim() ?? "");
const foreign = computed(() => {
  const tag = sheet.value?.language;
  return tag && story.value && matchLanguage(tag) !== language() ? languageName(tag) : null;
});
const facts = computed(() => {
  const s = sheet.value;
  if (!s) return [];
  const released = s.released && dayOnly(s.released);
  const rows: [string, string | null][] = [
    [t("game.developer"), s.developer],
    [t("game.publisher"), s.publisher === s.developer ? null : s.publisher],
    [t("game.genres"), s.genres.join(", ")],
    [t("game.released"), released],
  ];
  return rows.filter((row): row is [string, string] => Boolean(row[1]));
});

const broken = ref(new Set<string>());
const shots = computed(() => (sheet.value?.screenshots ?? []).filter((url) => !broken.value.has(url)));
/** Un identifiant YouTube devient une adresse : sa forme est revérifiée ici. */
const trailer = computed(() => {
  const found = sheet.value?.trailer;
  return found && (found.kind === "stream" || /^[\w-]{11}$/.test(found.video_id)) ? found : null;
});
const player = ref<InstanceType<typeof TrailerPlayer>>();
const backdrop = computed(() => shots.value[0] ?? null);
const ready = ref<string | null>(null);
// La colonne de droite suit la lecture, sauf si elle dépasse la fenêtre : on n'en verrait jamais le bas.
const side = ref<HTMLElement>();
const fits = ref(false);
const measure = (): void => void (fits.value = (side.value?.offsetHeight ?? Infinity) < innerHeight - 90);
let watcher: ResizeObserver | undefined;
watch(side, (element) => {
  watcher?.disconnect();
  if (!element) return;
  watcher = new ResizeObserver(measure);
  watcher.observe(element);
  measure();
});
onMounted(() => addEventListener("resize", measure));
onUnmounted(() => {
  removeEventListener("resize", measure);
  watcher?.disconnect();
});

// Capture agrandie
const viewer = ref<HTMLDialogElement>();
const at = ref<number | null>(null);
async function enlarge(index: number): Promise<void> {
  void player.value?.stop();
  at.value = index;
  await nextTick();
  viewer.value?.showModal();
}
function turn(step: number): void {
  const n = shots.value.length;
  if (at.value !== null && n > 0) at.value = (at.value + step + n) % n;
}
function turnByKey(event: KeyboardEvent): void {
  const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
  if (step) turn(document.documentElement.dir === "rtl" ? -step : step);
}

function leave(event: KeyboardEvent): void {
  // Échap ferme d'abord la capture agrandie.
  if (event.key === "Escape" && !document.fullscreenElement && !event.defaultPrevented && at.value === null) closeGame();
}
onMounted(() => addEventListener("keydown", leave));
onUnmounted(() => removeEventListener("keydown", leave));
</script>

<template>
  <div class="sky" aria-hidden="true">
    <img v-if="known?.cover_url" class="blur" :src="known.cover_url" alt="" referrerpolicy="no-referrer" />
    <img v-if="backdrop" :key="backdrop" class="view" :class="{ ready: ready === backdrop }" :src="backdrop" alt="" referrerpolicy="no-referrer" @load="ready = backdrop" />
  </div>

  <button class="quiet back" type="button" @click="closeGame"><Icon name="back" />{{ t("tour.back") }}</button>
  <Problem />

  <section v-if="!known" class="missing" :aria-busy="!history && !app.historyError">
    <template v-if="history || app.historyError">
      <h1 class="screen-title">{{ apiErrorText(history ? "unknown_offer" : app.historyError!).what }}</h1>
      <p class="prose dim">{{ apiErrorText(history ? "unknown_offer" : app.historyError!).todo }}</p>
      <button v-if="!history" class="quiet retry" type="button" @click="followFocus(loadHistory)">{{ t("button.retry") }}</button>
    </template>
    <h1 v-else class="sr">{{ t("game.loading") }}</h1>
  </section>

  <template v-else>
    <header>
      <Cover :id="id" class="jacket" :url="known.cover_url" :kind="offer?.kind ?? 'game'" :store="known.store" whole />
      <div>
        <h1 class="lead-title">{{ title }}</h1>
        <DlcNote class="dlc" :item="known" />
        <p class="line starts" :class="{ sr: !when }">{{ when }}<span class="sr">{{ ` ${STORES[known.store]}` }}</span></p>
        <p v-if="status" class="mark" :class="status.icon"><Icon :name="status.icon" />{{ status.text }}<UndoButton v-if="offer" :offer="offer" /></p>
        <p v-if="price" class="price">{{ price }}</p>
        <p v-if="task" class="need"><strong>{{ t("sentence", { text: task.what }) }}</strong> {{ task.todo }}</p>
        <p v-else-if="failure" class="need"><strong>{{ t("sentence", { text: failure.what }) }}</strong> {{ failure.todo }}</p>
        <div class="buttons">
          <button :class="task || (offer && canRetry(offer)) ? 'go' : 'quiet'" type="button" :aria-disabled="busy" @click="open">
            <template v-if="busy">{{ t("button.window_open") }}</template>
            <template v-else>{{ task?.button ?? t(inClient ? "button.open_client" : "game.open", { store: STORES[known.store] }) }}<Icon name="open" /></template>
          </button>
          <OwnedButton v-if="offer && !upcoming" :offer="offer" :snapshot="snapshot" />
          <HideButton v-if="offer && !upcoming" :offer="offer" :snapshot="snapshot" />
        </div>
      </div>
    </header>

    <!-- Mêmes places que le contenu attendu : son arrivée ne déplace rien de visible. -->
    <div v-if="!sheet && !error" class="body split-view" aria-busy="true">
      <p class="sr" role="status">{{ t("game.loading") }}</p>
      <div class="side-view ghosts" aria-hidden="true">
        <dl><div v-for="n in 4" :key="n"><i /><i /></div></dl>
        <ul class="shots" :style="{ '--rest': 5 }"><li v-for="n in 6" :key="n"><i /></li></ul>
      </div>
      <div class="ghosts lines" aria-hidden="true"><i v-for="n in 9" :key="n" /></div>
    </div>

    <div v-else-if="error" class="note" role="alert">
      <Icon name="alert" />
      <p>{{ t("sentence", { text: error.what }) }} {{ error.todo }}</p>
      <button class="quiet" type="button" @click="followFocus(() => loadDetails(id))">{{ t("button.retry") }}</button>
    </div>

    <p v-else-if="sheet && !story && facts.length + shots.length === 0 && !trailer" class="dim">{{ t("game.nothing") }}</p>

    <div v-else-if="sheet" class="body" :class="{ 'split-view': (trailer || shots.length) && story }">
      <div v-if="facts.length || shots.length || trailer" ref="side" class="side-view" :class="{ follows: fits }">
        <dl v-if="facts.length">
          <div v-for="[name, value] in facts" :key="name">
            <dt class="dim small">{{ name }}</dt>
            <dd>{{ value }}</dd>
          </div>
        </dl>
        <ul v-if="shots.length || trailer" class="shots" :style="{ '--rest': Math.max(3, shots.length - (trailer ? 0 : 1)) }" :aria-label="t('game.screenshots')">
          <li v-if="trailer" class="film"><TrailerPlayer ref="player" :trailer="trailer" :cover="backdrop ?? known.cover_url" /></li>
          <li v-for="(url, i) in shots" :key="url">
            <button type="button" :aria-label="t('game.screenshot', { n: i + 1, total: shots.length })" @click="enlarge(i)">
              <img :src="url" alt="" decoding="async" referrerpolicy="no-referrer" @error="broken.add(url)" />
            </button>
          </li>
        </ul>
      </div>
      <section v-if="story" class="text" aria-labelledby="about">
        <h2 id="about" class="section-title">{{ t("game.about") }}</h2>
        <Story :key="story" :text="story" :language="sheet.language" />
        <p v-if="foreign" class="dim small foreign">{{ t("game.language", { language: foreign }) }}</p>
      </section>
    </div>
  </template>

  <dialog ref="viewer" :aria-label="t('game.screenshots')" @close="at = null" @keydown="turnByKey" @click.self="viewer?.close()">
    <template v-if="at !== null && shots[at]">
      <img :src="shots[at]" :alt="t('game.screenshot', { n: at + 1, total: shots.length })" referrerpolicy="no-referrer" @click="viewer?.close()" />
      <div class="turn">
        <template v-if="shots.length > 1">
          <button class="quiet" type="button" :aria-label="t('game.previous')" @click="turn(-1)"><Icon name="back" /></button>
          <p role="status">{{ t("tour.step", { n: at + 1, total: shots.length }) }}</p>
          <button class="quiet next" type="button" :aria-label="t('game.next')" @click="turn(1)"><Icon name="back" /></button>
        </template>
        <button class="quiet" type="button" autofocus @click="viewer?.close()">{{ t("window.close") }}</button>
      </div>
    </template>
  </dialog>
</template>

<style scoped>
/* Grande image en fond, fondue dans la page. Elle a sa place dès le départ. */
.sky { position: absolute; inset: 0 0 auto; z-index: -1; height: clamp(22rem, 62vh, 46rem); overflow: hidden; mask-image: linear-gradient(#000 25%, transparent); }
.sky img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
.blur { opacity: 0.3; scale: 1.2; filter: blur(36px); }
/* Doux : ni pixels d'une petite image, ni texte d'une capture derrière le titre. */
.view { scale: 1.05; filter: blur(9px); opacity: 0; transition: opacity 0.35s; }
.view.ready { opacity: 0.3; } /* une image blanche laisse encore 4,5 de contraste au texte */
.blur { transition: opacity 0.35s; }
.sky:has(.ready) .blur { opacity: 0; }
.retry { margin-top: 1.2rem; }

.back { align-self: flex-start; background: rgb(43 45 48 / 0.82); }
.back .icon:dir(rtl), .next .icon { scale: -1 1; }
.next .icon:dir(rtl) { scale: none; }

header { display: grid; grid-template-columns: clamp(9.5rem, min(17vw, 34vh), 21rem) minmax(0, 1fr); gap: clamp(1.5rem, 2.6vw, 3.4rem); align-items: end; }
.jacket { view-transition-name: jaquette; box-shadow: 0 1rem 2.6rem rgb(0 0 0 / 0.5); }
header h1 { overflow-wrap: anywhere; }
.line, .dlc { margin-top: 0.6rem; }
.dlc { color: var(--text); } /* sur une image */
.dlc + .line { margin-top: 0.3rem; }
.mark { display: flex; align-items: baseline; gap: 0.45rem; margin-top: 0.3rem; }
.mark .icon { position: relative; top: 0.17em; }
.mark.check .icon, .mark.spin .icon { color: var(--accent); }
.price { margin-top: 0.3rem; font-weight: 600; }
.need { max-width: 56ch; margin-top: 0.8rem; text-wrap: pretty; }
strong { font-weight: 600; }
.buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 0.6rem; margin-top: 1.2rem; }
.buttons .quiet { background: var(--lift-2); }

/* Petite fenêtre : informations, captures, puis le texte. Grande : le texte à gauche, le reste à droite. */
.body { display: grid; gap: 1.8rem; }
.text, .lines { max-width: 61ch; } /* 65 à 75 signes par ligne */
.foreign { margin-top: 0.9rem; }
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: 0.9rem 1.6rem; }
dd { overflow-wrap: anywhere; }
.side-view { display: grid; gap: 1.4rem; align-content: start; }

/* La place de chaque image est réservée avant son arrivée. */
.shots { display: grid; grid-template-columns: repeat(3, 1fr); gap: 0.8rem; }
.shots li > button, .shots i { display: block; width: 100%; aspect-ratio: 16 / 9; padding: 0; overflow: hidden; border: 0; border-radius: 10px; background: var(--cover-0); }
.shots li > button { cursor: zoom-in; }
.shots li > button img { display: block; width: 100%; height: 100%; object-fit: contain; transition: scale 0.2s; } /* entière, même si elle n'est pas en 16:9 */
.shots li > button:hover img { scale: 1.03; }

/* En lecture, la vidéo prend toute la largeur. */
.film:has(.playing) { grid-column: 1 / -1; }

.ghosts { animation: appear 0.2s 0.25s ease-out backwards; }
.lines i, .ghosts dl i { display: block; height: 0.9rem; margin-bottom: 0.8rem; border-radius: 6px; background: var(--cover-0); }
.lines i:last-child, .ghosts dl i:first-child { width: 58%; }
.ghosts dl i { height: 0.8rem; margin-bottom: 0.55rem; }
@keyframes appear { from { opacity: 0; } }

@media (min-width: 1280px) {
  .split-view { grid-template-columns: minmax(0, 61ch) minmax(0, 1fr); gap: clamp(2rem, 3.2vw, 4.5rem); }
  .split-view > .side-view { grid-column: 2; grid-row: 1; align-self: start; }
  .split-view > .text, .split-view > .lines { grid-column: 1; grid-row: 1; }
  .split-view dl { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .follows { position: sticky; top: 1.4rem; }
  /* Une grande capture, les autres en vignettes sur une seule ligne. */
  .split-view .shots { grid-template-columns: repeat(var(--rest), 1fr); }
  .split-view .shots li:first-child { grid-column: 1 / -1; }
}

.note { display: flex; flex-wrap: wrap; align-items: center; gap: 0.7rem; }
.note p { flex: 0 1 auto; max-width: 56ch; }

dialog { width: min(96vw, 150vh); max-width: none; max-height: none; padding: 0; border: 0; background: none; color: var(--text); }
dialog::backdrop { background: rgb(10 11 12 / 0.9); }
dialog img { display: block; width: 100%; max-height: calc(92vh - 5rem); object-fit: contain; border-radius: 10px; cursor: zoom-out; }
.turn { display: flex; align-items: center; justify-content: center; gap: 0.8rem; margin-top: 0.9rem; }
.turn p { min-width: 5rem; text-align: center; font-variant-numeric: tabular-nums; }
@media (min-width: 2200px) {
  .split-view dl { grid-template-columns: repeat(4, auto); justify-content: space-between; }
}
/* Écran très large : la page s'arrête avant le bord, l'image s'efface au lieu d'être coupée net. */
@media (min-width: 2660px) {
  .sky { mask-image: linear-gradient(#000 25%, transparent), linear-gradient(to right, #000 60%, transparent); mask-composite: intersect; }
  .sky:dir(rtl) { mask-image: linear-gradient(#000 25%, transparent), linear-gradient(to left, #000 60%, transparent); }
}
</style>
