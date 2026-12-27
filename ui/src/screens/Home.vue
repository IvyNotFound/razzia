<script setup lang="ts">
import { computed } from "vue";
import type { AppSnapshot, OfferView, StoreId } from "../contract/contract";
import { consentFirst } from "../lib/consent";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { statePose } from "../lib/mascot";
import { canDeclare, expiredStores, failureText, modeOf, needsLogin, needsUser, noAccount, statusText, STORES, taskText, titleOf } from "../lib/text";
import { moment, past, remaining } from "../lib/time";
import Mascot from "../parts/Mascot.vue";
import { app, login, markOwned, openOffer } from "../store";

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
const empty = computed(() => {
  const { current, upcoming, phase, last_check_at: last, failing_stores: failing, settings } = props.snapshot;
  if (current.length + upcoming.length > 0) return null;
  if (phase === "checking") return { what: "Recherche en cours", todo: "Les offres trouvées apparaîtront ici." };
  if (last === null)
    return { what: "Pas encore de contrôle", todo: "Les offres apparaîtront ici après le premier contrôle." };
  const followed = (Object.keys(STORES) as StoreId[]).filter((store) => settings.modes[store] !== "off");
  if (followed.length === 0)
    return { what: "Toutes les boutiques sont désactivées", todo: "Réactivez-en une dans les réglages pour suivre ses offres." };
  if (followed.every((store) => failing.includes(store)))
    return { what: "Aucune boutique n’a répondu", todo: "Les offres apparaîtront ici après un contrôle réussi." };
  return {
    what: "Aucun jeu offert en ce moment",
    todo: "Dès qu’un jeu payant devient gratuit à conserver sur une boutique suivie, il apparaît ici.",
  };
});

// Rien à montrer : il cherche encore, ou il revient bredouille.
const emptyPose = computed(() => {
  const pose = statePose(props.snapshot, app.now);
  if (pose !== "dort") return pose;
  return props.snapshot.last_check_at === null ? "patiente" : "perdu";
});

const list = new Intl.ListFormat("fr-FR");
const names = (stores: StoreId[]): string => list.format(stores.map((store) => STORES[store].name));
const notices = computed(() => {
  const { failing_stores: failing, phase } = props.snapshot;
  const found: { text: string; link?: string }[] = [];
  if (failing.length > 0 && phase !== "offline")
    found.push({
      text:
        failing.length === 1
          ? `${names(failing)} n’a pas répondu au dernier contrôle. Ses offres peuvent manquer ici, razzia réessaiera au prochain.`
          : `${names(failing)} n’ont pas répondu au dernier contrôle. Leurs offres peuvent manquer ici, razzia réessaiera au prochain.`,
    });
  const expired = expiredStores(props.snapshot).filter(
    (store) => !tasks.value.some((o) => o.store === store && needsLogin(o, props.snapshot)),
  );
  for (const store of expired)
    found.push({
      text: `${STORES[store].name} a fermé votre session. ${
        modeOf(props.snapshot.settings, store) === "auto"
          ? "razzia n’y ajoute plus rien en attendant."
          : "razzia ne sait plus quels jeux vous y avez déjà."
      }`,
      link: "Se reconnecter",
    });
  if (noAccount(props.snapshot) && !tasks.value.some((o) => needsLogin(o, props.snapshot)))
    found.push({ text: "Aucune boutique n’est connectée. razzia repère les offres, mais ne peut rien ajouter.", link: "Connecter une boutique" });
  return found;
});

const waiting = (offer: OfferView): boolean =>
  app.pending.has(needsLogin(offer, props.snapshot) ? `login:${offer.store}` : `open:${offer.id}`);

function act(offer: OfferView): void {
  if (waiting(offer)) return;
  if (consentFirst(offer, props.snapshot)) {
    location.hash = "#/comptes";
    return;
  }
  void (needsLogin(offer, props.snapshot) ? login(offer.store) : openOffer(offer.id));
}
</script>

<template>
  <div class="home">
    <h1 class="sr">Accueil</h1>

    <ul v-if="notices.length" class="notices">
      <li v-for="notice in notices" :key="notice.text">
        <Icon name="alert" />
        <p class="prose">{{ notice.text }} <a v-if="notice.link" href="#/comptes">{{ notice.link }}</a></p>
      </li>
    </ul>

    <section v-if="first" :key="first.id" class="focus" aria-labelledby="todo">
      <Cover :id="first.id" class="art" :url="first.cover_url" :kind="first.kind" whole />
      <div>
        <p class="dim name">{{ titleOf(first) }}</p>
        <h2 id="todo" class="screen-title">{{ taskText(first, snapshot).what }}</h2>
        <p class="todo">{{ taskText(first, snapshot).todo }}</p>
        <button class="go" type="button" :aria-disabled="waiting(first)" @click="act(first)">
          <template v-if="waiting(first)">Fenêtre ouverte</template>
          <template v-else>{{ taskText(first, snapshot).button }}<Icon v-if="!consentFirst(first, snapshot)" name="open" /></template>
        </button>
        <button v-if="canDeclare(first, snapshot)" class="plain" type="button" @click="markOwned(first.id)">Je l’ai ajouté</button>
        <p v-if="!hasDeadline(first)" class="dim">Le jeu reste sur votre compte.</p>
        <p v-else-if="first.ends_at && ended(first)" class="dim">Offre terminée {{ past(first.ends_at, app.now) }}</p>
        <p v-else-if="first.ends_at" class="dim">
          Encore {{ remaining(first.ends_at, app.now) }}, jusqu’à {{ moment(first.ends_at, app.now) }}
        </p>
        <p v-else class="dim">Date de fin inconnue</p>
      </div>
    </section>

    <section v-if="next.length" class="rows aside">
      <h2 class="section-title">Ensuite</h2>
      <ul>
        <li v-for="offer in next" :key="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div class="text">
            <h3 class="item-title">{{ titleOf(offer) }}</h3>
            <p class="dim small">{{ taskText(offer, snapshot).what }}</p>
            <button v-if="canDeclare(offer, snapshot)" class="plain own small" type="button" @click="markOwned(offer.id)">
              Je l’ai ajouté<span class="sr">{{ ` : ${titleOf(offer)}` }}</span>
            </button>
          </div>
          <span v-if="hasDeadline(offer)" class="left dim">{{ remaining(offer.ends_at, app.now) }}</span>
          <button class="quiet" type="button" :aria-disabled="waiting(offer)" @click="act(offer)">
            {{ waiting(offer) ? "Fenêtre ouverte" : taskText(offer, snapshot).button
            }}<span class="sr"> pour {{ titleOf(offer) }}</span>
          </button>
        </li>
      </ul>
    </section>

    <section v-if="failed.length" class="rows failed">
      <h2 class="section-title">Non ajoutés</h2>
      <ul>
        <li v-for="offer in failed" :key="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div v-if="offer.failure" class="text">
            <h3 class="item-title">{{ titleOf(offer) }}</h3>
            <p class="small prose">{{ failureText(offer.failure, offer.store).what }}.</p>
            <p class="dim small prose">{{ failureText(offer.failure, offer.store).todo }}</p>
            <button v-if="canDeclare(offer, snapshot)" class="plain own small" type="button" @click="markOwned(offer.id)">
              Je l’ai ajouté<span class="sr">{{ ` : ${titleOf(offer)}` }}</span>
            </button>
          </div>
          <span class="left dim">{{ remaining(offer.ends_at, app.now) }}</span>
          <button
            v-if="offer.failure && failureText(offer.failure, offer.store).open"
            class="quiet"
            type="button"
            :aria-disabled="waiting(offer)"
            @click="act(offer)"
          >
            {{ waiting(offer) ? "Fenêtre ouverte" : `Ouvrir ${STORES[offer.store].name}`
            }}<span class="sr"> pour {{ titleOf(offer) }}</span>
          </button>
        </li>
      </ul>
    </section>

    <section v-if="shelf.length" class="shelf">
      <h2 class="section-title">En cours</h2>
      <ul :style="{ '--n': shelf.length }">
        <li v-for="offer in shelf" :key="offer.id">
          <Cover :id="offer.id" :url="offer.cover_url" :kind="offer.kind" whole />
          <h3 class="item-title" :title="titleOf(offer)">{{ titleOf(offer) }}</h3>
          <p class="dim small">
            {{ STORES[offer.store].name }}, {{ ended(offer) ? "offre terminée" : offer.ends_at ? `encore ${remaining(offer.ends_at, app.now)}` : "fin inconnue" }}
          </p>
          <p class="mark small" :class="statusText(offer, snapshot).icon">
            <Icon :name="statusText(offer, snapshot).icon" />{{ statusText(offer, snapshot).text }}
          </p>
        </li>
      </ul>
    </section>

    <section v-if="snapshot.upcoming.length" class="rows upcoming" :class="{ aside: shelf.length }">
      <h2 class="section-title">À venir</h2>
      <ul>
        <li v-for="offer in snapshot.upcoming" :key="offer.id">
          <Cover :id="offer.id" class="thumb" :url="offer.cover_url" :kind="offer.kind" />
          <div class="text">
            <h3 class="item-title">{{ titleOf(offer) }}</h3>
            <p class="dim small">
              {{ STORES[offer.store].name }}{{ offer.starts_at ? `, dès ${moment(offer.starts_at, app.now)}` : ", date inconnue" }}
            </p>
          </div>
        </li>
      </ul>
    </section>

    <section v-if="empty" class="empty">
      <Mascot class="big" :pose="emptyPose" />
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
.go { margin: 1.4rem 0.5rem 1rem 0; }
.own { margin: 0.1rem 0 0 -0.4rem; padding: 0.15rem 0.4rem; text-decoration: underline; text-underline-offset: 0.2em; }

.rows li { display: flex; align-items: center; gap: 1rem; padding: 0.42rem 0; }
.thumb { width: 2.9rem; border-radius: 6px; }
.text { flex: 1; min-width: 0; }
.rows .quiet { min-width: 8.6rem; }
.left { font-variant-numeric: tabular-nums; white-space: nowrap; }
.failed { max-width: 62rem; }
.failed li { padding: 0.7rem 0; }

.shelf ul { display: grid; max-width: calc(var(--n) * clamp(14.5rem, 17vw, 22rem)); grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: 1.6rem clamp(1rem, 1.6vw, 2rem); }
.shelf h3 { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; margin-top: 0.8rem; font-size: 1.14rem; }
.mark { display: flex; align-items: baseline; gap: 0.45rem; margin-top: 0.45rem; }
.mark .icon { position: relative; top: 0.17em; }
.mark.check .icon, .mark.spin .icon { color: var(--accent); }

.empty p { margin-top: 0.7rem; }

@media (min-width: 1700px) {
  .home { grid-template-columns: minmax(0, 1fr) 25rem; }
  .home:has(.aside .quiet) { grid-template-columns: minmax(0, 1fr) 33rem; }
  .home > * { grid-column: 1 / -1; }
  .focus:has(+ .aside), .shelf:has(+ .aside) { grid-column: 1; }
  .aside { grid-column: 2; }
  .thumb { width: 3.8rem; border-radius: 8px; }
  .rows li { padding: 0.6rem 0; }
}
</style>
