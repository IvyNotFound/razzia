import { computed, reactive, shallowReactive, shallowRef, watch } from "vue";
import { type Api, type Link, toApiError } from "./api";
import { followFocus } from "./lib/focus";
import { canLogin, needsUser, opensInClient } from "./lib/text";
import type { ApiError, AppSnapshot, GameDetails, History, Settings } from "./contract/contract";

export const snapshot = shallowRef<AppSnapshot | null>(null);
export const history = shallowRef<History | null>(null);
/** Fiches déjà lues, et ce qui a empêché de lire les autres. */
export const details = shallowReactive(new Map<string, GameDetails | ApiError>());
export const app = reactive({
  now: 0,
  /** Version de razzia, masquée tant qu'on ne la connaît pas. */
  version: "",
  loadError: null as ApiError | null,
  historyError: null as ApiError | null,
  /** Base illisible : une version plus récente peut la réparer. `offline` si la recherche a échoué faute de réseau. */
  rescue: null as { version: string } | "offline" | null,
  /** Dernière commande refusée, affichée en haut de l'écran. */
  problem: null as ApiError | "unchanged" | "unseen" | "github" | null,
  /** Tutoriel rouvert depuis les réglages. */
  tour: false,
  /** La dernière recherche demandée n'a rien trouvé de plus récent. */
  latest: false,
  /** Offres ouvertes dans le logiciel de leur boutique : razzia ne verra pas la suite. */
  visited: new Set<string>(),
  /** Dernière offre masquée, tant qu'on peut revenir en arrière. `done` : le moteur a répondu. */
  hidden: null as { id: string; title: string; done: boolean } | null,
  /** Commandes en cours : `check`, `pause`, `login:epic`, `open:<offre>`. */
  pending: new Set<string>(),
});

let api: Api;

export function connect(source: Api): () => void {
  api = source;
  snapshot.value = null;
  history.value = null;
  Object.assign(app, { now: api.now(), loadError: null, historyError: null, problem: null, tour: false, version: "", latest: false, rescue: null, hidden: null });
  app.pending.clear();
  app.visited.clear();
  details.clear();
  const live = (next: AppSnapshot): void => {
    if (api !== source) return;
    app.now = api.now();
    app.loadError = null;
    // Un état identique annonce une nouveauté de l'historique, comme des genres trouvés.
    if (JSON.stringify(next) === JSON.stringify(snapshot.value)) void loadHistory();
    snapshot.value = next;
  };
  void source.onSnapshot(live).catch(() => (app.loadError ??= "internal"));
  void load();
  void source.getVersion().then((version) => api === source && (app.version = version)).catch(() => {});
  const timer = setInterval(() => (app.now = api.now()), 30_000);
  return () => clearInterval(timer);
}

export async function load(): Promise<void> {
  const source = api;
  app.loadError = null;
  try {
    const first = await source.getSnapshot();
    // Un événement arrivé entre-temps est plus récent.
    if (api === source) snapshot.value ??= first;
  } catch (error) {
    if (api !== source) return;
    app.loadError = toApiError(error);
    void findRescue();
  }
}

/** Sans état lisible, le moteur ne sait plus que chercher et installer une version. */
export async function findRescue(): Promise<void> {
  const source = api;
  app.rescue = null;
  for (;;) {
    const found = await source.searchUpdate().catch(toApiError);
    if (api !== source || snapshot.value) return;
    // La recherche automatique est en cours.
    if (found === "busy") await new Promise((done) => setTimeout(done, 3_000));
    else return void (app.rescue = found === "offline" ? found : found === null || found === "internal" ? null : { version: found });
    if (api !== source || snapshot.value) return;
  }
}

export async function loadHistory(): Promise<void> {
  const source = api;
  app.historyError = null;
  try {
    const next = await source.getHistory();
    if (api === source) history.value = next;
  } catch (error) {
    if (api === source) app.historyError = toApiError(error);
  }
}

export async function loadDetails(id: string): Promise<void> {
  const source = api;
  // Une fiche lue le reste ; une erreur se retente.
  if (typeof details.get(id) === "object") return;
  details.delete(id);
  const asked = snapshot.value?.settings.language;
  const found = await source.getDetails(id).catch(toApiError);
  if (api === source && asked === snapshot.value?.settings.language) details.set(id, found);
}
// La description suit la langue choisie.
watch(() => snapshot.value?.settings.language, () => details.clear());

/** L'historique change quand une offre vient d'être acquise. */
const acquired = computed(
  () =>
    snapshot.value?.current
      .filter((offer) => offer.state === "acquired")
      .map((offer) => offer.id)
      .join() ?? null,
);
watch(
  acquired,
  (ids) => {
    if (ids !== null) void loadHistory();
  },
  { flush: "sync" },
);

const run = (key: string, command: () => Promise<void>): Promise<boolean> => followFocus(() => execute(key, command));

async function execute(key: string, command: () => Promise<void>): Promise<boolean> {
  if (app.pending.has(key)) return false;
  app.pending.add(key);
  app.problem = null;
  try {
    await command();
    return true;
  } catch (error) {
    const code = toApiError(error);
    // Une mise à jour vient de GitHub : la panne peut être chez lui.
    app.problem = code === "offline" && key.startsWith("update:") ? "github" : code;
    return false;
  } finally {
    app.pending.delete(key);
  }
}

export const checkNow = () => run("check", () => api.checkNow());
export const setPaused = (paused: boolean) => run("pause", () => api.setPaused(paused));
export const login = (store: "epic" | "gog" | "steam") => run(`login:${store}`, () => api.login(store));
export const logout = (store: "epic" | "gog" | "steam") => run(`logout:${store}`, () => api.logout(store));
export const openOffer = (id: string) =>
  run(`open:${id}`, async () => {
    const find = (from: AppSnapshot | null) => from?.current.find((offer) => offer.id === id);
    const before = find(snapshot.value);
    const elsewhere = before && snapshot.value && opensInClient({ ...before, offer: before }, snapshot.value);
    await api.openOffer(id);
    // Le logiciel de la boutique rend la main aussitôt : rien n'a pu changer encore.
    if (elsewhere) return void app.visited.add(id);
    const after = find(await api.getSnapshot());
    // Fenêtre refermée sans effet visible : le dire plutôt que de laisser l'écran inchangé.
    // Rien à dire si razzia n'attendait rien de cette visite.
    const expected = before && snapshot.value && (before.failure !== null || needsUser(before, snapshot.value));
    if (expected && after && before.state === after.state && before.action === after.action) app.problem = canLogin(before.store, snapshot.value!.settings) ? "unchanged" : "unseen";
  });
/** Un jeu déclaré entre dans l'historique, et en sort si l'on revient dessus. */
const declare = (offer: string, command: (offer: string) => Promise<void>) =>
  run(`own:${offer}`, async () => {
    await command(offer);
    app.visited.delete(offer);
    await loadHistory();
  });
export const markOwned = (offer: string) => declare(offer, (id) => api.markOwned(id));
export const unmarkOwned = (offer: string) => declare(offer, (id) => api.unmarkOwned(id));
/** Le clavier est guidé par `focusAfter` : la carte disparaît. */
export async function hideOffer(id: string, title: string): Promise<boolean> {
  app.hidden = { id, title, done: false };
  const done = await execute(`hide:${id}`, () => api.dismissOffer(id));
  if (app.hidden?.id === id) app.hidden = done ? { id, title, done } : null;
  return done;
}
export async function restoreOffer(id: string): Promise<boolean> {
  const done = await execute(`hide:${id}`, () => api.restoreOffer(id));
  if (done && app.hidden?.id === id) app.hidden = null;
  return done;
}
export const searchUpdate = () => {
  app.latest = false;
  return run("update:search", async () => void (app.latest = (await api.searchUpdate()) === null));
};
export const installUpdate = () => run("update:install", () => api.installUpdate());
export const openLink = (link: Link) => run(`link:${link}`, () => api.openLink(link));
export const saveSettings = (settings: Settings) => run("settings", () => api.saveSettings(settings));
