import { type Api, toApiError } from "../api";
import type { AccountState, ApiError, AppSnapshot, GameDetails, Genre, History, OfferView, StoreId, StoreMode, Trailer, UpdateView } from "../contract/contract";
import { opensInClient, STORE_IDS } from "../lib/text";
import { hash, motif, MOTIF_VIEW } from "../lib/motif";

export type Fixture = { now: string; snapshot: AppSnapshot; history: History };

const files = import.meta.glob<Fixture>("../contract/fixtures/*.json", { eager: true, import: "default" });
export const FIXTURES: Record<string, Fixture> = Object.fromEntries(
  Object.entries(files).map(([path, fixture]) => [path.replace(/^.*\/|\.json$/g, ""), fixture]),
);

export type Options = {
  dry?: boolean;
  /** Saved language; the browser's by default. */
  language?: string | undefined;
  /** Fake images, tall or wide, or a broken address. */
  covers?: "tall" | "wide" | "broken" | undefined;
  mode?: Partial<Record<StoreId, StoreMode>>;
  account?: Partial<Record<StoreId, AccountState | "busy">>;
  /** This store's games are not added yet. */
  waiting?: StoreId;
  /** Error returned by every command. */
  fail?: ApiError | undefined;
  /** Error or endless wait while loading. */
  load?: ApiError | "wait" | undefined;
  history?: ApiError | "wait" | undefined;
  /** `false`: games with no known genre. */
  genres?: boolean;
  /** The Steam game is a DLC. */
  dlc?: boolean;
  /** Installed store clients, and the choice of the web page. */
  clients?: StoreId[];
  web?: boolean;
  /** Games added to the history. */
  games?: number;
  /** Game page: error, waiting, partial, empty, no screenshots, long, or in another language. */
  sheet?: ApiError | "wait" | "partial" | "empty" | "foreign" | "long" | "arabic" | "no_shots" | undefined;
  /** Razzia update; `null`: this program does not update itself. */
  update?: Partial<UpdateView> | null;
  /** The search finds nothing. */
  latest?: boolean;
  /** Trailer of the game page; like the real stores by default: a video for Steam, YouTube for GOG, none for Epic. */
  trailer?: Trailer | null;
  /** Duration of operations, in ms. */
  delay?: number;
};

const PALETTES = [
  ["#16324a", "#2f6f8f", "#e8a75d", "#f6e3bd"],
  ["#3b1d2e", "#8c2f45", "#e4674e", "#f5c98b"],
  ["#1c3a2f", "#3f7d58", "#a9c46c", "#f2eec4"],
  ["#2a2448", "#5a4d9c", "#d98cb3", "#fbe3d6"],
  ["#4a2c17", "#a5602b", "#e0b04c", "#fbf0cf"],
] as const;

function fakeCover(id: string, shape: "tall" | "wide" | "shot"): string {
  const palette = PALETTES[(hash(id) >>> 9) % PALETTES.length] ?? PALETTES[0];
  const paths = motif(id).map((s) => {
    const fill = `fill="${palette[s.tone]}"`;
    return s.c ? `<circle ${fill} cx="${s.c[0]}" cy="${s.c[1]}" r="${s.c[2]}"/>` : `<path ${fill} d="${s.d}"/>`;
  });
  const size = {
    tall: `viewBox="${MOTIF_VIEW}" width="600" height="750"`,
    wide: `viewBox="0 38 100 46.7" width="460" height="215"`,
    shot: `viewBox="0 36 100 56.25" width="640" height="360"`,
  }[shape];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" ${size}><path fill="${palette[0]}" d="M0 0h100v125H0z"/>${paths.join("")}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

const STORY = [
  "The mist has settled over the valley, and silence with it. You are the last gardener of the estate: light the greenhouses again one by one, bring back what had vanished, and find out why everyone left.",
  "Every plant has a mind of its own. Some only like the rain, others remember the people who planted them. By listening to them, you will open paths, wake old machines and meet some very odd residents.",
  "An exploration game with no combat and no timer, to be played at your own pace, alone or with a friend on the same screen. Expect about ten hours for the story, and many more to fill the whole herbarium.",
];
const FOREIGN = [STORY[0], "<b>Every plant has a mind of its own.</b> Some only like the rain, others remember the people who planted them."];
/** Shaped like real pages: headings in capitals, bullet lists, a lot of text. */
const LONG = [
  "SET OUT FOR A VALLEY THAT CHANGES WITH EVERY TIDE",
  STORY[0],
  "The estate covers seven hanging gardens, linked by canals that the mist has frozen. It is up to you to divert the water, turn the bridges and rotate the towers to open a way where there was none.",
  "FEATURES",
  "• Architectural puzzles solved by looking at things differently, never against the clock.\n• More than sixty plants to revive, each with its own character and melody.\n• A hand-drawn herbarium that fills up as you play, with the memories of the former gardeners.\n• A soundtrack performed live, which follows your gestures.",
  "A WORLD THAT REMEMBERS",
  STORY[1],
  "The residents change too. Some have been waiting for you for years, others no longer know why they are there. Their stories cross, and the end of yours depends on those you took the time to hear.",
  "PLAY TOGETHER",
  "A second player can join you at any time on the same screen. Each of you holds a lantern, and some doors only open when both lights meet.",
  STORY[2],
  "ACCESSIBILITY",
  "• Larger texts and stronger contrasts\n• No action to repeat quickly\n• Gradual hints, whenever you ask for them",
];
const ARABIC = [
  "انحسر الضباب عن الوادي وحلّ معه الصمت. أنت آخر بستاني في المزرعة: أعد إضاءة البيوت الزجاجية واحدًا تلو الآخر، وأعد الحياة إلى ما اختفى، واكتشف لماذا رحل الجميع.",
  "• أكثر من ستين نبتة، ولكل منها طباعها ولحنها.\n• ألغاز معمارية تُحل بتغيير زاوية النظر، بلا سباق مع الوقت.\n• دفتر مرسوم باليد يمتلئ كلما تقدمت في اللعبة.",
  "لكل نبتة طباعها. بعضها لا يحب إلا المطر، وبعضها يتذكر من زرعه. أصغِ إليها لتفتح دروبًا جديدة وتوقظ آلات قديمة وتلتقي بسكان غريبي الأطوار.",
];
function fakeTrailer(id: string): Trailer | null {
  if (id.startsWith("steam:")) return { kind: "stream", url: "/fake/trailer.m3u8", poster: fakeCover(`${id}-trailer`, "shot") };
  return id.startsWith("gog:") ? { kind: "youtube", video_id: "fake-000000" } : null;
}
function fakeSheet(id: string, title: string, kind: Options["sheet"]): GameDetails {
  const empty = { id, title, description: null, language: null, developer: null, publisher: null, genres: [], genre_codes: [], released: null, screenshots: [], trailer: null };
  if (kind === "empty") return empty;
  if (kind === "partial") return { ...empty, developer: "Elder Tree Studio", genres: ["Adventure"] };
  return {
    ...empty,
    description: ({ foreign: FOREIGN, long: LONG, arabic: ARABIC }[kind as string] ?? STORY).join("\n\n"),
    // Claims the interface language, as a store answering in it would.
    language: { foreign: "en", arabic: "ar" }[kind as string] ?? "fr",
    developer: "Elder Tree Studio",
    publisher: "Lantern Press",
    genres: ["Adventure", "Exploration", "Indie"],
    released: "2024-03-14",
    trailer: fakeTrailer(id),
    screenshots: Array.from({ length: kind === "no_shots" ? 0 : 6 }, (_, i) => fakeCover(`${id}-${i}`, "shot")),
  };
}

/** Mimics `FakeApi` (`crates/fakes`), with a frozen clock. */
export function fakeApi(name: string, options: Options = {}): Api & { snapshot(): AppSnapshot; calls: string[] } {
  const source = structuredClone(FIXTURES[name] ?? FIXTURES.active) as Fixture;
  const { snapshot, history } = source;
  const now = Date.parse(source.now);
  const calls: string[] = [];
  const hidden = new Map<string, { offer: OfferView; at: number }>();
  const undo = new Map<string, Partial<OfferView>>();
  const listeners = new Set<(snapshot: AppSnapshot) => void>();

  snapshot.settings.language = options.language ?? null;
  if (options.update === null) snapshot.update = null;
  else if (snapshot.update) Object.assign(snapshot.update, options.update);
  snapshot.dry_run ||= options.dry ?? false;
  Object.assign(snapshot.settings.modes, options.mode);
  for (const account of snapshot.accounts) {
    const state = options.account?.[account.store];
    if (state === "busy") account.busy = true;
    else if (state) account.state = state;
  }
  for (const offer of snapshot.current) if (offer.store === options.waiting) offer.state = "confirmed";
  const CODES: Genre[] = ["action", "adventure", "rpg", "strategy", "puzzle", "racing", "narrative"];
  if (options.genres === false) for (const item of [...snapshot.current, ...history.items]) item.genre_codes = [];
  for (let i = 0; i < (options.games ?? 0); i++) {
    const [store, title, minor] = [STORE_IDS[i % 3]!, `Game ${i + 1}`, 999 + i * 100];
    history.items.push({
      id: `${store}:game-${i}`, store, kind: "game", title, base_game: null, cover_url: null, original_price: { minor, currency: "EUR" },
      acquired_at: new Date(now - (i + 10) * 5 * 86_400_000).toISOString(), genre_codes: i % 9 > 6 ? [] : [CODES[i % 9]!], declared: false,
    });
    if (history.saved[0]) history.saved[0].minor += minor;
  }
  if (options.dlc)
    for (const item of [...snapshot.current, ...history.items])
      if (item.store === "steam")
        Object.assign(item, { kind: "dlc", title: "The Northern Lands", base_game: { product_ref: "1", title: "Turbo Taupe", is_free: false } });
  if (options.clients) snapshot.clients = options.clients;
  if (options.web) snapshot.settings.open_in = "web";
  if (options.covers)
    for (const item of [...snapshot.current, ...snapshot.upcoming, ...history.items])
      if (!("kind" in item) || item.kind === "game")
        item.cover_url = options.covers === "broken" ? "/missing.png" : fakeCover(item.id, options.covers);

  const wait = (ms = options.delay ?? 0) => new Promise<void>((done) => setTimeout(done, ms));
  const change = (edit: () => void): void => {
    edit();
    // Unreadable database: no state is sent.
    if (options.load) return;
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
      if (opensInClient({ ...offer, offer }, snapshot)) return;
      await wait();
      change(() => Object.assign(offer, { state: "acquired", action: null, failure: null }));
    }),
    markOwned: command("mark_owned", (id: string) => {
      const offer = snapshot.current.find((o) => o.id === id);
      if (!offer) throw "unknown_offer" satisfies ApiError;
      const connected = account(offer.store)?.state === "connected";
      if (connected && snapshot.settings.modes[offer.store] !== "notify") throw "internal" satisfies ApiError;
      undo.set(id, { state: offer.state, action: offer.action, failure: offer.failure });
      const { store, kind, title, base_game, cover_url, original_price, genre_codes } = offer;
      history.items.unshift({ id, store, kind, title, base_game, cover_url, original_price, genre_codes, acquired_at: source.now, declared: true });
      change(() => Object.assign(offer, { state: "already_owned", action: null, failure: null, declared: true }));
    }),
    unmarkOwned: command("unmark_owned", (id: string) => {
      const offer = snapshot.current.find((o) => o.id === id);
      if (!offer?.declared) throw "internal" satisfies ApiError;
      history.items = history.items.filter((item) => item.id !== id);
      change(() => Object.assign(offer, undo.get(id), { declared: false }));
    }),
    dismissOffer: command("dismiss_offer", (id: string) => {
      const at = snapshot.current.findIndex((o) => o.id === id);
      if (at < 0) throw "unknown_offer" satisfies ApiError;
      hidden.set(id, { offer: snapshot.current[at]!, at });
      change(() => void snapshot.current.splice(at, 1));
    }),
    restoreOffer: command("restore_offer", (id: string) => {
      const kept = hidden.get(id);
      if (!kept) throw "unknown_offer" satisfies ApiError;
      hidden.delete(id);
      change(() => void snapshot.current.splice(kept.at, 0, kept.offer));
    }),
    getDetails: async (id: string) => {
      await wait();
      if (options.sheet === "wait") await new Promise(() => {});
      const about = [...snapshot.current, ...snapshot.upcoming, ...history.items].find((o) => o.id === id);
      if (!about) throw "unknown_offer" satisfies ApiError;
      const kind = options.sheet;
      if (kind && toApiError(kind) === kind) throw kind;
      const found = fakeSheet(id, about.title, kind);
      return options.trailer === undefined ? found : { ...found, trailer: options.trailer };
    },
    searchUpdate: async () => {
      calls.push("search_update");
      if (options.fail) throw options.fail;
      const { update } = snapshot;
      if (!update) throw "internal" satisfies ApiError;
      if (snapshot.phase === "offline") throw "offline" satisfies ApiError;
      change(() => (update.stage = "searching"));
      await wait();
      change(() => Object.assign(update, { stage: "idle", available: options.latest ? null : "1.1.0" }));
      return update.available;
    },
    // Installs nothing: the real command closes the application, or answers with an error.
    installUpdate: command("install_update", async () => {
      const { update } = snapshot;
      if (["checking", "claiming"].includes(snapshot.phase)) throw "busy" satisfies ApiError;
      if (snapshot.phase === "offline") throw "offline" satisfies ApiError;
      if (update) change(() => (update.stage = "downloading"));
      await wait();
      if (update) change(() => (update.stage = "idle"));
      throw "update_refused" satisfies ApiError;
    }),
    getVersion: async () => "1.0.0",
    openLink: command("open_link", () => {}),
    saveSettings: command("save_settings", (settings: AppSnapshot["settings"]) => change(() => (snapshot.settings = settings))),
  };
}
