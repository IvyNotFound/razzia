import type { Api } from "../api";
import type { AccountState, ApiError, AppSnapshot, History, StoreId, StoreMode } from "../contract/contract";
import { hash, motif, MOTIF_VIEW } from "../lib/motif";

export type Fixture = { now: string; snapshot: AppSnapshot; history: History };

const files = import.meta.glob<Fixture>("../contract/fixtures/*.json", { eager: true, import: "default" });
export const FIXTURES: Record<string, Fixture> = Object.fromEntries(
  Object.entries(files).map(([path, fixture]) => [path.replace(/^.*\/|\.json$/g, ""), fixture]),
);

export type Options = {
  dry?: boolean;
  /** Langue enregistrée ; par défaut celle du navigateur. */
  language?: string | undefined;
  /** Images fictives, en hauteur ou en largeur, ou adresse cassée. */
  covers?: "tall" | "wide" | "broken" | undefined;
  mode?: Partial<Record<StoreId, StoreMode>>;
  account?: Partial<Record<StoreId, AccountState | "busy">>;
  /** Les jeux de cette boutique ne sont pas encore ajoutés. */
  waiting?: StoreId;
  /** Erreur rendue par toutes les commandes. */
  fail?: ApiError | undefined;
  /** Erreur ou attente sans fin au chargement. */
  load?: ApiError | "wait" | undefined;
  history?: ApiError | "wait" | undefined;
  /** Durée des opérations, en ms. */
  delay?: number;
};

const PALETTES = [
  ["#16324a", "#2f6f8f", "#e8a75d", "#f6e3bd"],
  ["#3b1d2e", "#8c2f45", "#e4674e", "#f5c98b"],
  ["#1c3a2f", "#3f7d58", "#a9c46c", "#f2eec4"],
  ["#2a2448", "#5a4d9c", "#d98cb3", "#fbe3d6"],
  ["#4a2c17", "#a5602b", "#e0b04c", "#fbf0cf"],
] as const;

function fakeCover(id: string, shape: "tall" | "wide"): string {
  const palette = PALETTES[(hash(id) >>> 9) % PALETTES.length] ?? PALETTES[0];
  const paths = motif(id).map((s) => {
    const fill = `fill="${palette[s.tone]}"`;
    return s.c ? `<circle ${fill} cx="${s.c[0]}" cy="${s.c[1]}" r="${s.c[2]}"/>` : `<path ${fill} d="${s.d}"/>`;
  });
  const size = shape === "tall" ? `viewBox="${MOTIF_VIEW}" width="600" height="750"` : `viewBox="0 38 100 46.7" width="460" height="215"`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" ${size}><path fill="${palette[0]}" d="M0 0h100v125H0z"/>${paths.join("")}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** Imite `FakeApi` (`crates/fakes`), horloge figée. */
export function fakeApi(name: string, options: Options = {}): Api & { snapshot(): AppSnapshot; calls: string[] } {
  const source = structuredClone(FIXTURES[name] ?? FIXTURES.active) as Fixture;
  const { snapshot, history } = source;
  const now = Date.parse(source.now);
  const calls: string[] = [];
  const listeners = new Set<(snapshot: AppSnapshot) => void>();

  snapshot.settings.language = options.language ?? null;
  snapshot.dry_run ||= options.dry ?? false;
  Object.assign(snapshot.settings.modes, options.mode);
  for (const account of snapshot.accounts) {
    const state = options.account?.[account.store];
    if (state === "busy") account.busy = true;
    else if (state) account.state = state;
  }
  for (const offer of snapshot.current) if (offer.store === options.waiting) offer.state = "confirmed";
  if (options.covers)
    for (const item of [...snapshot.current, ...snapshot.upcoming, ...history.items])
      if (!("kind" in item) || item.kind === "game")
        item.cover_url = options.covers === "broken" ? "/absente.png" : fakeCover(item.id, options.covers);

  const wait = (ms = options.delay ?? 0) => new Promise<void>((done) => setTimeout(done, ms));
  const change = (edit: () => void): void => {
    edit();
    for (const listener of listeners) listener(structuredClone(snapshot));
  };
  async function answer<T>(fault: ApiError | "wait" | undefined, value: T): Promise<T> {
    if (fault === "wait") await new Promise(() => {});
    if (fault) throw fault;
    return structuredClone(value);
  }
  function command<A extends unknown[]>(label: string, act: (...args: A) => Promise<void> | void) {
    return async (...args: A): Promise<void> => {
      calls.push([label, ...args.map((arg) => (typeof arg === "object" ? JSON.stringify(arg) : String(arg)))].join(" "));
      if (options.fail) throw options.fail;
      await act(...args);
    };
  }
  const account = (store: StoreId) => snapshot.accounts.find((a) => a.store === store);

  return {
    calls,
    snapshot: () => snapshot,
    now: () => now,
    onSnapshot: async (listener) => void listeners.add(listener),
    getSnapshot: () => answer(options.load, snapshot),
    getHistory: () => answer(options.history, history),
    checkNow: command("check_now", async () => {
      if (snapshot.phase === "offline") throw "offline" satisfies ApiError;
      change(() => (snapshot.phase = "checking"));
      void wait().then(() => change(() => (snapshot.phase = "idle")));
    }),
    setPaused: command("set_paused", (paused: boolean) =>
      change(() => {
        snapshot.phase = paused ? "paused" : "idle";
        snapshot.next_check_at = paused ? null : new Date(now + 6 * 3_600_000).toISOString();
      }),
    ),
    login: command("login", async (store: StoreId) => {
      const target = account(store);
      if (!target) return;
      change(() => (target.busy = true));
      await wait();
      change(() => {
        Object.assign(target, { busy: false, state: "connected", checked_at: source.now });
        for (const offer of snapshot.current)
          if (offer.store === store && offer.action === "session_expired")
            Object.assign(offer, { state: "confirmed", action: null });
      });
    }),
    logout: command("logout", (store: StoreId) =>
      change(() => Object.assign(account(store) ?? {}, { state: "disconnected", checked_at: source.now })),
    ),
    openOffer: command("open_offer", async (id: string) => {
      const offer = snapshot.current.find((o) => o.id === id);
      if (!offer) throw "unknown_offer" satisfies ApiError;
      await wait();
      change(() => Object.assign(offer, { state: "acquired", action: null, failure: null }));
    }),
    markOwned: command("mark_owned", (id: string) => {
      const offer = snapshot.current.find((o) => o.id === id);
      if (!offer) throw "unknown_offer" satisfies ApiError;
      const connected = account(offer.store)?.state === "connected";
      if (connected && snapshot.settings.modes[offer.store] !== "notify") throw "internal" satisfies ApiError;
      change(() => Object.assign(offer, { state: "already_owned", action: null, failure: null }));
    }),
    saveSettings: command("save_settings", (settings: AppSnapshot["settings"]) => change(() => (snapshot.settings = settings))),
  };
}
