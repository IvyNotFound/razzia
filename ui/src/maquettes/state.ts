import { computed, reactive } from "vue";
import type { AppSnapshot, History } from "../contract/contract";
import actionRequired from "../contract/fixtures/action_required.json";
import active from "../contract/fixtures/active.json";
import { hash, motif, MOTIF_VIEW } from "../lib/motif";

type Fixture = { now: string; snapshot: AppSnapshot; history: History };
export const FIXTURES = { active, action_required: actionRequired } as unknown as Record<string, Fixture>;

const PALETTES = [
  ["#16324a", "#2f6f8f", "#e8a75d", "#f6e3bd"],
  ["#3b1d2e", "#8c2f45", "#e4674e", "#f5c98b"],
  ["#1c3a2f", "#3f7d58", "#a9c46c", "#f2eec4"],
  ["#2a2448", "#5a4d9c", "#d98cb3", "#fbe3d6"],
  ["#4a2c17", "#a5602b", "#e0b04c", "#fbf0cf"],
];

/** Image de remplacement en couleurs, pour juger une maquette sans vraie jaquette. */
export function fakeCover(id: string): string {
  const palette = PALETTES[(hash(id) >>> 9) % PALETTES.length] ?? [];
  const paths = motif(id).map((s) => {
    const fill = `fill="${palette[s.tone]}"`;
    return s.c ? `<circle ${fill} cx="${s.c[0]}" cy="${s.c[1]}" r="${s.c[2]}"/>` : `<path ${fill} d="${s.d}"/>`;
  }).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${MOTIF_VIEW}"><path fill="${palette[0]}" d="M0 0h100v125H0z"/>${paths}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

const params = new URLSearchParams(location.search);
export const mock = reactive({
  direction: params.get("d") === "b" ? "b" : "a",
  state: params.get("s") === "action_required" ? "action_required" : "active",
  covers: params.has("covers"),
  checking: false,
  done: [] as string[],
});

const fixture = computed(() => FIXTURES[mock.state] as Fixture);
export const now = computed(() => Date.parse(fixture.value.now));
export const history = computed(() => fixture.value.history);
export const snapshot = computed<AppSnapshot>(() => {
  const source = fixture.value.snapshot;
  const dress = (offer: AppSnapshot["current"][number]) => ({
    ...offer,
    cover_url: mock.covers && offer.kind === "game" ? fakeCover(offer.id) : offer.cover_url,
    ...(mock.done.includes(offer.id) ? { state: "acquired" as const, action: null } : {}),
  });
  return { ...source, current: source.current.map(dress), upcoming: source.upcoming.map(dress) };
});

export const actions = computed(() => snapshot.value.current.filter((o) => o.action !== null));
export const others = computed(() => snapshot.value.current.filter((o) => o.action === null));

export function check(): void {
  mock.checking = true;
  setTimeout(() => (mock.checking = false), 1600);
}
export const resolve = (id: string): void => void mock.done.push(id);

export const NAV = ["Accueil", "Historique", "Comptes", "Réglages"] as const;
