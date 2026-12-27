<script setup lang="ts">
import { computed } from "vue";
import type { OfferView } from "../contract/contract";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { actionText, headline, money, stateText, STORES } from "../lib/text";
import { clock, duration, moment } from "../lib/time";
import { actions, check, history, mock, NAV, now, others, resolve, snapshot } from "./state";

const first = computed(() => actions.value[0]);
const next = computed(() => actions.value.slice(1));
const left = (offer: OfferView): string => duration(Date.parse(offer.ends_at ?? "") - now.value);
const owned = (offer: OfferView): boolean => offer.state === "acquired" || offer.state === "already_owned";

const notes = computed(() => {
  const accounts = snapshot.value.accounts;
  const expired = accounts.find((a) => a.state === "expired");
  const connected = accounts.filter((a) => a.state === "connected").length;
  return [
    "",
    `${history.value.saved.map(money).join(" + ")} économisés`,
    expired ? `${STORES[expired.store]} à reconnecter` : `${connected} connectés`,
    "",
  ];
});
</script>

<template>
  <div class="b">
    <header class="side">
      <p class="brand">razzia</p>
      <div class="status">
        <h1>{{ headline(actions.length) }}</h1>
        <p>Prochain contrôle à {{ clock(snapshot.next_check_at ?? "") }}</p>
        <button class="quiet" type="button" :disabled="mock.checking" @click="check">
          <Icon name="refresh" />{{ mock.checking ? "Contrôle en cours" : "Contrôler maintenant" }}
        </button>
      </div>
      <nav aria-label="Écrans">
        <button v-for="(item, i) in NAV" :key="item" type="button" :aria-current="i === 0 ? 'page' : undefined">
          {{ item }}<small v-if="notes[i]">{{ notes[i] }}</small>
        </button>
      </nav>
    </header>

    <main :class="{ busy: first }">
      <section v-if="first?.action" :key="first.id" class="focus" aria-label="À faire maintenant">
        <Cover :id="first.id" class="art" :url="first.cover_url" :kind="first.kind" />
        <div class="say">
          <p class="meta">{{ first.title }}</p>
          <h2>{{ actionText(first.action, first.store).what }}</h2>
          <p class="todo">{{ actionText(first.action, first.store).todo }}</p>
          <button class="go" type="button" @click="resolve(first.id)">
            {{ actionText(first.action, first.store).button }}<Icon name="open" />
          </button>
          <p class="meta">Encore {{ left(first) }}, jusqu’à {{ moment(first.ends_at ?? "", now) }}</p>
        </div>
      </section>

      <section v-if="next.length" class="queue">
        <h2>Ensuite</h2>
        <ul>
          <li v-for="offer in next" :key="offer.id">
            <Cover :id="offer.id" class="art" :url="offer.cover_url" :kind="offer.kind" />
            <div v-if="offer.action">
              <h3>{{ offer.title }}</h3>
              <p>{{ actionText(offer.action, offer.store).what }}</p>
            </div>
            <span class="left">{{ left(offer) }}</span>
            <button v-if="offer.action" class="quiet" type="button" @click="resolve(offer.id)">
              {{ actionText(offer.action, offer.store).button }}<span class="sr"> pour {{ offer.title }}</span>
            </button>
          </li>
        </ul>
      </section>

      <section v-if="others.length" class="shelf">
        <h2>En cours</h2>
        <ul :style="{ maxWidth: `${others.length * 22}rem` }">
          <li v-for="offer in others" :key="offer.id">
            <Cover :id="offer.id" class="art" :url="offer.cover_url" :kind="offer.kind" />
            <h3>{{ offer.title }}</h3>
            <p>{{ STORES[offer.store] }}, encore {{ left(offer) }}</p>
            <p class="mark" :class="{ owned: owned(offer) }">
              <Icon :name="owned(offer) ? 'check' : 'clock'" />{{ stateText(offer, snapshot) }}
            </p>
          </li>
        </ul>
      </section>

      <section v-if="snapshot.upcoming.length" class="queue">
        <h2>À venir</h2>
        <ul>
          <li v-for="offer in snapshot.upcoming" :key="offer.id">
            <Cover :id="offer.id" class="art" :url="offer.cover_url" :kind="offer.kind" />
            <div>
              <h3>{{ offer.kind === "mystery" ? "Jeu mystère" : offer.title }}</h3>
              <p>{{ STORES[offer.store] }}, dès {{ moment(offer.starts_at ?? "", now) }}</p>
            </div>
          </li>
        </ul>
      </section>
    </main>
  </div>
</template>

<style>
[data-direction="b"] body { background: #1e1f21; }
</style>

<style scoped>
.b {
  --side: #161718; --bg: #1e1f21; --lift: #2b2d30; --text: #f4f4f3; --dim: #a9acb0; --accent: #62d2a8;
  --cover-0: #2a2c2f; --cover-1: #383b3f; --cover-2: #4d5156; --cover-3: #7c8187;
  display: grid; grid-template-columns: clamp(16.5rem, 21vw, 28rem) minmax(0, 1fr); min-height: 100vh;
  color: var(--text); background: var(--bg); line-height: 1.45;
  font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif;
}
.b :focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
.b .icon { stroke-linecap: round; stroke-linejoin: round; }
.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
h1, h2, h3, .brand { font-family: "Segoe UI Variable Display", "Segoe UI", sans-serif; }

.side { position: sticky; top: 0; height: 100vh; display: flex; flex-direction: column; gap: 1.5rem; padding: 1.7rem clamp(1.4rem, 1.6vw, 2.4rem); background: var(--side); }
.brand { font-weight: 700; font-size: 1.15rem; }
.status { margin-block: auto; }
h1 { font-size: clamp(1.9rem, 1.45rem + 0.95vw, 3rem); font-weight: 600; line-height: 1.12; letter-spacing: -0.02em; text-wrap: balance; }
.status p { margin: 0.9rem 0 1.3rem; color: var(--dim); }
nav { display: grid; gap: 0.15rem; margin: 0 -0.75rem; }
nav button { display: flex; justify-content: space-between; align-items: baseline; gap: 0.6rem; padding: 0.5rem 0.75rem; border: 0; border-radius: 8px; background: none; color: var(--text); text-align: left; }
nav button:hover { background: #222426; }
nav button[aria-current] { background: var(--lift); font-weight: 600; }
nav small { color: var(--dim); font-size: 0.86rem; white-space: nowrap; font-weight: 400; }

.quiet, .go { display: inline-flex; align-items: center; justify-content: center; gap: 0.55rem; border: 0; border-radius: 8px; transition: background 0.12s; }
.quiet { padding: 0.5rem 0.9rem; background: var(--lift); }
.quiet:hover:not(:disabled) { background: #393c40; }
.quiet:disabled { color: var(--dim); }
.quiet:disabled .icon { animation: turn 0.9s linear infinite; }
.go { padding: 0.7rem 1.3rem; background: var(--accent); color: #06231a; font-weight: 600; font-size: 1.07rem; }
.go:hover { background: #7fe0bb; }
@keyframes turn { to { rotate: 360deg; } }

main { align-self: center; display: grid; gap: 2rem clamp(2rem, 4vw, 6rem); padding: 1.8rem clamp(1.8rem, 3.6vw, 6rem); max-width: 104rem; }
.art { border-radius: 10px; aspect-ratio: 4 / 5; }
section > h2 { color: var(--dim); margin-bottom: 0.8rem; }

.focus { display: grid; grid-template-columns: clamp(12rem, 19vw, 24rem) minmax(0, 1fr); gap: clamp(1.6rem, 2.6vw, 3.6rem); align-items: center; animation: arrive 0.22s ease-out; }
@keyframes arrive { from { opacity: 0; translate: 0 10px; } }
.focus h2 { margin: 0.35rem 0 0.7rem; font-size: clamp(1.6rem, 1.2rem + 0.95vw, 2.7rem); font-weight: 600; line-height: 1.15; letter-spacing: -0.015em; text-wrap: balance; }
.todo { max-width: 44ch; font-size: 1.07rem; text-wrap: pretty; }
.meta { color: var(--dim); }
.go { margin: 1.4rem 0 1rem; }

.queue li { display: flex; align-items: center; gap: 1rem; padding: 0.42rem 0; }
.queue .art { width: 2.9rem; border-radius: 6px; }
.queue li > div { flex: 1; min-width: 0; }
.queue p { color: var(--dim); font-size: 0.93rem; }
.queue .quiet { min-width: 8.6rem; }
.left { color: var(--dim); font-variant-numeric: tabular-nums; white-space: nowrap; }
h3 { font-weight: 600; line-height: 1.25; }

.shelf ul { display: grid; grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr)); gap: 1.6rem clamp(1rem, 1.6vw, 2rem); }
.shelf h3 { margin-top: 0.8rem; font-size: 1.14rem; }
.shelf p { color: var(--dim); font-size: 0.93rem; }
.shelf .mark { display: flex; align-items: center; gap: 0.45rem; margin-top: 0.45rem; color: var(--text); }
.owned .icon { color: var(--accent); }

@media (min-width: 1700px) {
  main { grid-template-columns: minmax(0, 1fr) 25rem; align-items: center; }
  main.busy { grid-template-columns: minmax(0, 1fr) 34rem; }
  .queue .art { width: 3.8rem; }
  .queue li { padding: 0.6rem 0; }
}
</style>
