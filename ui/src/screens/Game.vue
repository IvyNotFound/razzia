<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import type { AppSnapshot } from "../contract/contract";
import { language, languageName, t } from "../i18n";
import { matchLanguage } from "../i18n/list";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { act, waiting } from "../lib/task";
import { apiErrorText, canDeclare, canRetry, failureText, money, needsUser, statusText, STORES, taskText, titleOf } from "../lib/text";
import { dayOnly, fullDate, moment, remaining } from "../lib/time";
import Problem from "../parts/Problem.vue";
import { closeGame } from "../router";
import { app, details, history, loadDetails, markOwned, openOffer } from "../store";

const props = defineProps<{ id: string; snapshot: AppSnapshot }>();

// Ce que razzia sait déjà s'affiche tout de suite.
const upcoming = computed(() => props.snapshot.upcoming.find((o) => o.id === props.id));
const offer = computed(() => upcoming.value ?? props.snapshot.current.find((o) => o.id === props.id));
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
  else void openOffer(props.id);
}

/** L'état du jeu en une ligne. */
const status = computed(() => {
  if (acquired.value) return { icon: "check" as const, text: `${t("status.acquired")} · ${fullDate(acquired.value.acquired_at)}` };
  if (!offer.value || upcoming.value || task.value || failure.value) return null;
  return statusText(offer.value, props.snapshot);
});
const when = computed(() => {
  const o = offer.value;
  if (!o) return "";
  if (upcoming.value) return o.starts_at ? t("offer.starts", { when: moment(o.starts_at, app.now) }) : t("offer.start_unknown");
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
const paragraphs = computed(() => (sheet.value?.description ?? "").split(/\n\s*\n/).map((p) => p.trim()).filter(Boolean));
const foreign = computed(() => {
  const tag = sheet.value?.language;
  return tag && paragraphs.value.length > 0 && matchLanguage(tag) !== language() ? languageName(tag) : null;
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
const backdrop = computed(() => shots.value[0] ?? null);
const ready = ref<string | null>(null);

// Capture agrandie
const viewer = ref<HTMLDialogElement>();
const at = ref<number | null>(null);
async function enlarge(index: number): Promise<void> {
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
  if (event.key === "Escape" && !event.defaultPrevented && at.value === null) closeGame();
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

  <section v-if="!known" class="missing" :aria-busy="!history">
    <template v-if="history">
      <h1 class="screen-title">{{ apiErrorText("unknown_offer").what }}</h1>
      <p class="prose dim">{{ apiErrorText("unknown_offer").todo }}</p>
    </template>
  </section>

  <template v-else>
    <header>
      <Cover :id="id" class="jacket" :url="known.cover_url" :kind="offer?.kind ?? 'game'" />
      <div>
        <h1 class="lead-title">{{ title }}</h1>
        <p class="line">{{ STORES[known.store] }}<template v-if="when"> · {{ when }}</template></p>
        <p v-if="status" class="mark" :class="status.icon"><Icon :name="status.icon" />{{ status.text }}</p>
        <p v-if="price" class="price">{{ price }}</p>
        <p v-if="task" class="need"><strong>{{ t("sentence", { text: task.what }) }}</strong> {{ task.todo }}</p>
        <p v-else-if="failure" class="need"><strong>{{ t("sentence", { text: failure.what }) }}</strong> {{ failure.todo }}</p>
        <div class="buttons">
          <button :class="task || (offer && canRetry(offer)) ? 'go' : 'quiet'" type="button" :aria-disabled="busy" @click="open">
            <template v-if="busy">{{ t("button.window_open") }}</template>
            <template v-else>{{ task?.button ?? t("game.open", { store: STORES[known.store] }) }}<Icon name="open" /></template>
          </button>
          <button v-if="offer && !upcoming && canDeclare(offer, snapshot)" class="plain" type="button" @click="markOwned(offer.id)">{{ t("button.owned") }}</button>
        </div>
      </div>
    </header>

    <div v-if="!sheet && !error" class="body" aria-busy="true">
      <p class="sr" role="status">{{ t("game.loading") }}</p>
      <div class="ghosts" aria-hidden="true"><i v-for="n in 6" :key="n" /></div>
      <div class="ghosts facts" aria-hidden="true"><i v-for="n in 4" :key="n" /></div>
    </div>

    <div v-else-if="error" class="note" role="alert">
      <Icon name="alert" />
      <p>{{ t("sentence", { text: error.what }) }} {{ error.todo }}</p>
      <button class="quiet" type="button" @click="loadDetails(id)">{{ t("button.retry") }}</button>
    </div>

    <p v-else-if="sheet && paragraphs.length + facts.length + shots.length === 0" class="dim">{{ t("game.nothing") }}</p>

    <template v-else-if="sheet">
      <div class="body">
        <section v-if="paragraphs.length" aria-labelledby="about">
          <h2 id="about" class="section-title">{{ t("game.about") }}</h2>
          <!-- Texte venu de la boutique : toujours affiché tel quel, jamais lu comme du HTML. -->
          <div class="story" :lang="sheet.language ?? undefined">
            <p v-for="(text, i) in paragraphs" :key="i" dir="auto">{{ text }}</p>
          </div>
          <p v-if="foreign" class="dim small">{{ t("game.language", { language: foreign }) }}</p>
        </section>
        <dl v-if="facts.length">
          <div v-for="[name, value] in facts" :key="name">
            <dt class="dim small">{{ name }}</dt>
            <dd>{{ value }}</dd>
          </div>
        </dl>
      </div>
      <section v-if="shots.length" aria-labelledby="shots">
        <h2 id="shots" class="section-title">{{ t("game.screenshots") }}</h2>
        <ul class="shots">
          <li v-for="(url, i) in shots" :key="url">
            <button type="button" :aria-label="t('game.screenshot', { n: i + 1, total: shots.length })" @click="enlarge(i)">
              <img :src="url" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" @error="broken.add(url)" />
            </button>
          </li>
        </ul>
      </section>
    </template>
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
.view { opacity: 0; transition: opacity 0.35s; }
.view.ready { opacity: 0.34; }

.back { align-self: flex-start; background: rgb(43 45 48 / 0.82); }
.back .icon:dir(rtl), .next .icon { scale: -1 1; }
.next .icon:dir(rtl) { scale: none; }

header { display: grid; grid-template-columns: clamp(9.5rem, min(17vw, 34vh), 21rem) minmax(0, 1fr); gap: clamp(1.5rem, 2.6vw, 3.4rem); align-items: end; }
.jacket { view-transition-name: jaquette; box-shadow: 0 1rem 2.6rem rgb(0 0 0 / 0.5); }
header h1 { overflow-wrap: anywhere; }
.line { margin-top: 0.6rem; }
.mark { display: flex; align-items: baseline; gap: 0.45rem; margin-top: 0.3rem; }
.mark .icon { position: relative; top: 0.17em; }
.mark.check .icon, .mark.spin .icon { color: var(--accent); }
.price { margin-top: 0.3rem; font-weight: 600; }
.need { max-width: 56ch; margin-top: 0.8rem; text-wrap: pretty; }
strong { font-weight: 600; }
.buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 0.6rem; margin-top: 1.2rem; }
.buttons .quiet { background: var(--lift-2); }

.body { display: grid; gap: 1.6rem clamp(2rem, 4vw, 5rem); }
.story { max-width: 70ch; font-size: 1.05rem; line-height: 1.6; }
.story p { white-space: pre-line; text-wrap: pretty; overflow-wrap: break-word; }
.story p + p, .story + p { margin-top: 0.9em; }
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: 1rem 1.6rem; align-content: start; padding-top: 1.2rem; border-top: 1px solid var(--line); }
dd { overflow-wrap: anywhere; }

.ghosts i { display: block; height: 0.9rem; margin-bottom: 0.8rem; border-radius: 6px; background: var(--cover-0); }
.ghosts { max-width: 46rem; animation: appear 0.2s 0.25s ease-out backwards; }
.ghosts i:last-child { width: 58%; }
@keyframes appear { from { opacity: 0; } }

.note { display: flex; flex-wrap: wrap; align-items: center; gap: 0.7rem; }
.note p { flex: 0 1 auto; max-width: 56ch; }

.shots { display: grid; grid-template-columns: repeat(auto-fill, minmax(clamp(11rem, 15vw, 19rem), 1fr)); gap: 0.9rem; }
.shots button { display: block; width: 100%; padding: 0; overflow: hidden; border: 0; border-radius: 10px; background: var(--cover-0); cursor: zoom-in; }
.shots img { display: block; width: 100%; aspect-ratio: 16 / 9; object-fit: cover; transition: scale 0.2s; }
.shots button:hover img { scale: 1.03; }

dialog { width: min(96vw, 150vh); max-width: none; max-height: none; padding: 0; border: 0; background: none; color: var(--text); }
dialog::backdrop { background: rgb(10 11 12 / 0.9); }
dialog img { display: block; width: 100%; max-height: calc(92vh - 5rem); object-fit: contain; border-radius: 10px; cursor: zoom-out; }
.turn { display: flex; align-items: center; justify-content: center; gap: 0.8rem; margin-top: 0.9rem; }
.turn p { min-width: 5rem; text-align: center; font-variant-numeric: tabular-nums; }

@media (min-width: 1200px) {
  .body { grid-template-columns: minmax(0, 70ch) minmax(14rem, 22rem); }
  dl { grid-template-columns: 1fr; padding: 0.2rem 0 0; border: 0; }
}
</style>
