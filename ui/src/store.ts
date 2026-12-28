import { computed, reactive, shallowReactive, shallowRef, watch } from "vue";
import { type Api, type Link, toApiError } from "./api";
import { followFocus } from "./lib/focus";
import { canLogin, needsUser, opensInClient } from "./lib/text";
import type { ApiError, AppSnapshot, GameDetails, History, Settings } from "./contract/contract";

export const snapshot = shallowRef<AppSnapshot | null>(null);
export const history = shallowRef<History | null>(null);
/** Game pages already read, and what prevented reading the others. */
export const details = shallowReactive(new Map<string, GameDetails | ApiError>());
export const app = reactive({
  now: 0,
  /** Razzia version, hidden until it is known. */
  version: "",
  loadError: null as ApiError | null,
  historyError: null as ApiError | null,
  /** Unreadable database: a newer version may repair it. `offline` if the search failed for lack of network. */
  rescue: null as { version: string } | "offline" | null,
  /** Last refused command, shown at the top of the screen. */
  problem: null as ApiError | "unchanged" | "unseen" | "github" | null,
  /** Tutorial reopened from Settings. */
  tour: false,
  /** The last requested search found nothing newer. */
  latest: false,
  /** Offers opened in their store's client: Razzia will not see what follows. */
  visited: new Set<string>(),
  /** Last hidden offer, while it can be undone. `done`: the engine has answered. */
  hidden: null as { id: string; title: string; done: boolean } | null,
  /** Commands in progress: `check`, `pause`, `login:epic`, `open:<offer>`. */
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
    // An identical state announces a change in the history, such as genres found.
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
    // An event that arrived in the meantime is more recent.
    if (api === source) snapshot.value ??= first;
  } catch (error) {
    if (api !== source) return;
    app.loadError = toApiError(error);
    void findRescue();
  }
}

/** Without a readable state, the engine can only search for a version and install it. */
export async function findRescue(): Promise<void> {
  const source = api;
  app.rescue = null;
  for (;;) {
    const found = await source.searchUpdate().catch(toApiError);
    if (api !== source || snapshot.value) return;
    // The automatic search is running.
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
  // A page that was read stays; an error is tried again.
  if (typeof details.get(id) === "object") return;
  details.delete(id);
  const asked = snapshot.value?.settings.language;
  const found = await source.getDetails(id).catch(toApiError);
  if (api === source && asked === snapshot.value?.settings.language) details.set(id, found);
}
// The description follows the chosen language.
watch(() => snapshot.value?.settings.language, () => details.clear());

/** The history changes when an offer has just been acquired. */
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
    // An update comes from GitHub: the failure may be on its side.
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
    // The store's client returns at once: nothing can have changed yet.
    if (elsewhere) return void app.visited.add(id);
    const after = find(await api.getSnapshot());
    // Window closed with no visible effect: say so rather than leave the screen unchanged.
    // Nothing to say if Razzia expected nothing from this visit.
    const expected = before && snapshot.value && (before.failure !== null || needsUser(before, snapshot.value));
    if (expected && after && before.state === after.state && before.action === after.action) app.problem = canLogin(before.store, snapshot.value!.settings) ? "unchanged" : "unseen";
  });
/** A declared game enters the history, and leaves it if the user undoes it. */
const declare = (offer: string, command: (offer: string) => Promise<void>) =>
  run(`own:${offer}`, async () => {
    await command(offer);
    app.visited.delete(offer);
    await loadHistory();
  });
export const markOwned = (offer: string) => declare(offer, (id) => api.markOwned(id));
export const unmarkOwned = (offer: string) => declare(offer, (id) => api.unmarkOwned(id));
/** `focusAfter` guides the focus: the card disappears. */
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
