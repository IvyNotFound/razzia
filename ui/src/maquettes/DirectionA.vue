<script setup lang="ts">
import { computed } from "vue";
import type { OfferView } from "../contract/contract";
import Cover from "../lib/Cover.vue";
import Icon from "../lib/Icon.vue";
import { actionText, headline, money, stateText, STORES } from "../lib/text";
import { clock, dayLabel, duration, midnightAfter, moment } from "../lib/time";
import { actions, check, history, mock, NAV, now, others, resolve, snapshot } from "./state";

const range = computed(() => {
  const ends = [...snapshot.value.current, ...snapshot.value.upcoming].map((o) => Date.parse(o.ends_at ?? ""));
  const span = Math.max(24 * 3_600_000, ...ends.filter(Number.isFinite).map((end) => end - now.value));
  return { from: now.value - span * 0.05, length: span * 1.09 };
});
const at = (time: number): number =>
  Math.min(100, Math.max(0, ((time - range.value.from) / range.value.length) * 100));

const days = computed(() => {
  const list: { time: number; left: number }[] = [];
  const end = range.value.from + range.value.length;
  for (let t = midnightAfter(now.value); t < end; t = midnightAfter(t)) list.push({ time: t, left: at(t) });
  return list;
});

type Row = { offer: OfferView; look: string; urgent: boolean; left: number; width: number; label: string; when: string; inside: boolean };

function row(offer: OfferView, upcoming = false): Row {
  const start = Date.parse(offer.starts_at ?? "") || now.value;
  const end = Date.parse(offer.ends_at ?? "") || range.value.from + range.value.length;
  const left = at(start);
  const right = at(end);
  return {
    offer,
    look: upcoming ? "upcoming" : offer.state,
    urgent: offer.action !== null && end - now.value < 24 * 3_600_000,
    left,
    width: right - left,
    label: upcoming ? "" : duration(end - now.value),
    when: moment((upcoming ? offer.starts_at : offer.ends_at) ?? "", now.value),
    inside: upcoming || right > 55,
  };
}

const groups = computed(() =>
  [
    { title: "À faire", rows: actions.value.map((o) => row(o)) },
    { title: "En cours", rows: others.value.map((o) => row(o)) },
    { title: "À venir", rows: snapshot.value.upcoming.map((o) => row(o, true)) },
  ].filter((group) => group.rows.length > 0),
);
const saved = computed(() => history.value.saved.map(money).join(" + "));
</script>

<template>
  <div class="a">
    <header class="bar">
      <p class="brand">razzia</p>
      <nav aria-label="Écrans">
        <button v-for="(item, i) in NAV" :key="item" type="button" :aria-current="i === 0 ? 'page' : undefined">
          {{ item }}
        </button>
      </nav>
      <button class="check" type="button" :disabled="mock.checking" @click="check">
        <Icon name="refresh" />{{ mock.checking ? "Contrôle en cours" : "Contrôler" }}
      </button>
    </header>

    <main>
      <div class="status">
        <h1>{{ headline(actions.length) }}</h1>
        <dl>
          <div><dt>Dernier contrôle</dt><dd>{{ clock(snapshot.last_check_at ?? "") }}</dd></div>
          <div><dt>Prochain contrôle</dt><dd>{{ clock(snapshot.next_check_at ?? "") }}</dd></div>
          <div class="saved"><dt>Économisé</dt><dd>{{ saved }}</dd></div>
        </dl>
      </div>

      <div class="board">
        <div class="lines" aria-hidden="true">
          <i v-for="day in days" :key="day.time" :style="{ left: `${day.left}%` }" />
        </div>
        <div class="lines over" aria-hidden="true"><i :style="{ left: `${at(now)}%` }" /></div>
        <div class="axis" aria-hidden="true">
          <span class="now" :style="{ right: `${100 - at(now)}%` }">{{ clock(new Date(now).toISOString()) }}</span>
          <span v-for="day in days" :key="day.time" :style="{ left: `${day.left}%` }">{{ dayLabel(day.time) }}</span>
        </div>

        <section v-for="group in groups" :key="group.title" :aria-label="group.title">
          <h2>{{ group.title }}</h2>
          <ul>
            <li v-for="r in group.rows" :key="r.offer.id" :class="[r.look, { urgent: r.urgent }]">
              <Cover :id="r.offer.id" class="thumb" :url="r.offer.cover_url" :kind="r.offer.kind" />
              <div class="who">
                <h3>{{ r.offer.kind === "mystery" ? "Jeu mystère" : r.offer.title }}</h3>
                <p>{{ STORES[r.offer.store] }}<template v-if="r.offer.original_price"> · {{ money(r.offer.original_price) }}</template></p>
              </div>
              <div class="track">
                <div class="line">
                  <span class="span" :style="{ left: `${r.left}%`, width: `${r.width}%` }" />
                  <span
                    class="time"
                    :class="{ inside: r.inside }"
                    :style="r.inside ? { right: `${100 - r.left - r.width}%` } : { left: `${r.left + r.width}%` }"
                  >
                    <b v-if="r.label">{{ r.label }}</b>
                    <span>{{ r.look === "upcoming" ? "dès " : "" }}{{ r.when }}</span>
                  </span>
                </div>
                <p v-if="r.offer.action" class="why" :style="{ marginLeft: `${at(now)}%` }">
                  <b>{{ actionText(r.offer.action, r.offer.store).what }}.</b>
                  {{ actionText(r.offer.action, r.offer.store).todo }}
                </p>
              </div>
              <div class="state">
                <button v-if="r.offer.action" type="button" @click="resolve(r.offer.id)">
                  {{ actionText(r.offer.action, r.offer.store).button }}
                  <span class="sr">pour {{ r.offer.title }}</span>
                </button>
                <template v-else-if="r.look === 'upcoming'">Annoncé</template>
                <template v-else>
                  <Icon :name="r.offer.state === 'acquired' || r.offer.state === 'already_owned' ? 'check' : 'clock'" />
                  {{ stateText(r.offer, snapshot) }}
                </template>
              </div>
            </li>
          </ul>
        </section>
      </div>
    </main>
  </div>
</template>

<style>
[data-direction="a"] body { background: #111; }
</style>

<style scoped>
.a {
  --bg: #111; --rule: #2a2a2a; --text: #f2f2f0; --dim: #a3a3a0; --accent: #ffd02e;
  --cover-0: #1d1d1d; --cover-1: #2b2b2b; --cover-2: #404040; --cover-3: #6a6a6a;
  --who: clamp(12.5rem, 15.5vw, 21rem); --thumb: clamp(4.4rem, 6.8vw, 9rem); --end: clamp(9.4rem, 12vw, 14rem);
  --pad: clamp(1.4rem, 2.6vw, 4rem);
  min-height: 100vh; max-width: 136rem; margin: 0 auto; color: var(--text); background: var(--bg);
  font-family: Bahnschrift, "DIN Alternate", "Segoe UI", sans-serif; font-stretch: 87.5%; line-height: 1.35;
}
.a :focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }

.bar { display: flex; align-items: center; gap: 1.6rem; padding: 0.7rem var(--pad); border-bottom: 1px solid var(--rule); }
.brand { font-weight: 700; font-size: 1.25rem; letter-spacing: -0.01em; }
nav { display: flex; gap: 0.2rem; margin-right: auto; }
nav button { padding: 0.35rem 0.7rem; border: 0; border-radius: 3px; background: none; color: var(--dim); }
nav button:hover { color: var(--text); }
nav button[aria-current] { color: var(--text); background: #242424; }
.check { display: inline-flex; gap: 0.5rem; align-items: center; padding: 0.4rem 0.85rem; border: 1px solid #555; border-radius: 3px; background: none; }
.check:hover:not(:disabled) { background: #242424; }
.check:disabled { color: var(--dim); }
.check:disabled .icon { animation: turn 0.9s linear infinite; }
@keyframes turn { to { rotate: 360deg; } }

.status { display: flex; align-items: end; justify-content: space-between; gap: 1rem 3rem; flex-wrap: wrap; padding: clamp(1.1rem, 2.4vw, 3.2rem) var(--pad) clamp(0.9rem, 1.8vw, 2.4rem); }
h1 { font-size: clamp(1.9rem, 1.2rem + 1.75vw, 3.6rem); font-weight: 600; font-stretch: 75%; line-height: 1.05; letter-spacing: -0.01em; text-wrap: balance; }
dl { display: flex; gap: 2rem; }
dt { color: var(--dim); font-size: 0.86rem; }
dd { font-size: 1.3rem; font-variant-numeric: tabular-nums; }

.board { position: relative; padding: 0 var(--pad) 2rem; }
.lines, .axis { margin-left: calc(var(--thumb) + var(--who)); margin-right: var(--end); }
.lines { position: absolute; inset: 0 var(--pad) 0; }
.lines i { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--rule); }
.lines.over { z-index: 1; pointer-events: none; }
.over i { width: 2px; margin-left: -1px; background: var(--accent); }
.axis { position: sticky; top: 0; z-index: 1; height: 1.8rem; font-size: 0.86rem; color: var(--dim); }
.axis span { position: absolute; top: 0.2rem; padding-left: 0.45rem; white-space: nowrap; }
.axis .now { padding: 0 0.5rem 0 0; color: var(--accent); font-weight: 600; }

section + section { margin-top: clamp(1.1rem, 2.4vh, 2rem); }
h2 { color: var(--dim); font-size: 0.93rem; padding-bottom: 0.35rem; }
li {
  position: relative; display: grid; grid-template-columns: var(--thumb) var(--who) minmax(0, 1fr) var(--end);
  align-items: center; padding: clamp(0.55rem, 1.5vh, 1.3rem) 0; border-top: 1px solid var(--rule);
}
.thumb { aspect-ratio: 16 / 9; border-radius: 2px; }
.who { padding: 0 1rem; min-width: 0; }
h3 { font-size: 1.14rem; font-weight: 600; line-height: 1.2; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }
.who p { color: var(--dim); font-size: 0.93rem; }

.line { position: relative; height: 1.75rem; }
.span { position: absolute; inset-block: 0; border-radius: 2px; background: #3b3b3b; }
.time { position: absolute; inset-block: 0; display: flex; align-items: center; gap: 0.5rem; padding: 0 0.6rem; white-space: nowrap; font-variant-numeric: tabular-nums; }
.time b { font-weight: 600; font-size: 1.07rem; }
.time span { color: #c9c9c6; font-size: 0.93rem; }
.confirmed .span { background: var(--bg); border: 1.5px solid #8a8a88; }
.already_owned .span { background: #262626; }
.upcoming .span { border: 1px solid #4a4a4a; background: repeating-linear-gradient(-55deg, #111 0 5px, #2e2e2e 5px 6.5px); }
.upcoming .time { background: var(--bg); inset-block: 0.3rem; margin-right: 0.4rem; }
.time:not(.inside) { background: var(--bg); }
.action_required .span { background: var(--bg); border: 1.5px solid var(--accent); }
.urgent .span { background: var(--accent); }
.urgent .inside, .urgent .inside span { color: #161200; }
.why { position: relative; width: fit-content; max-width: 62ch; margin-top: 0.3rem; padding: 0 0.6rem; background: var(--bg); color: #c9c9c6; font-size: 0.93rem; text-wrap: pretty; }
.why b { color: var(--text); font-weight: 600; }

.state { display: flex; gap: 0.5rem; align-items: center; padding-left: 1.1rem; font-size: 0.97rem; line-height: 1.2; }
.already_owned .state, .upcoming .state { color: var(--dim); }
.state button { width: 100%; padding: 0.5rem 0.7rem; border: 1.5px solid var(--accent); border-radius: 3px; background: none; color: var(--accent); font-weight: 600; transition: background 0.12s, color 0.12s; }
.urgent .state button, .state button:hover { background: var(--accent); color: #161200; }
</style>
