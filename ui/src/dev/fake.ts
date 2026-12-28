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
  /** `false` : jeux sans genre connu. */
  genres?: boolean;
  /** Le jeu Steam est un DLC. */
  dlc?: boolean;
  /** Logiciels de boutique installés, et choix de la page web. */
  clients?: StoreId[];
  web?: boolean;
  /** Jeux ajoutés à l'historique. */
  games?: number;
  /** Fiche d'un jeu : erreur, attente, incomplète, vide, sans capture, longue, ou dans une autre langue. */
  sheet?: ApiError | "wait" | "partial" | "empty" | "foreign" | "long" | "arabic" | "no_shots" | undefined;
  /** Mise à jour de razzia ; `null` : ce programme ne se met pas à jour. */
  update?: Partial<UpdateView> | null;
  /** La recherche ne trouve rien. */
  latest?: boolean;
  /** Bande-annonce de la fiche ; par défaut comme les vraies boutiques : Steam en vidéo, GOG sur YouTube, Epic sans. */
  trailer?: Trailer | null;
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
  "La brume est retombée sur la vallée, et avec elle le silence. Vous êtes la dernière jardinière du domaine : rallumez les serres une à une, faites repousser ce qui avait disparu, et découvrez pourquoi tout le monde est parti.",
  "Chaque plante a son caractère. Certaines n’aiment que la pluie, d’autres se souviennent des personnes qui les ont plantées. En les écoutant, vous ouvrirez des chemins, réveillerez de vieux mécanismes et rencontrerez des habitants bien étranges.",
  "Un jeu d’exploration sans combat ni chronomètre, à parcourir à son rythme, seul ou à deux sur le même écran. Comptez une dizaine d’heures pour l’histoire, et bien plus pour remplir tout l’herbier.",
];
const FOREIGN = [
  "The mist has settled over the valley, and silence with it. You are the last gardener of the estate: light the greenhouses again one by one, bring back what had vanished, and find out why everyone left.",
  "<b>Every plant has a mind of its own.</b> Some only like the rain, others remember the people who planted them.",
];
/** La forme des vraies fiches : intertitres en majuscules, listes à puces, beaucoup de texte. */
const LONG = [
  "EMBARQUEZ POUR UNE VALLÉE QUI CHANGE À CHAQUE MARÉE",
  STORY[0],
  "Le domaine s’étend sur sept jardins suspendus, reliés par des canaux que la brume a figés. À vous de détourner l’eau, de tourner les ponts et de faire pivoter les tours pour ouvrir un passage là où il n’y en avait pas.",
  "CARACTÉRISTIQUES",
  "• Des énigmes d’architecture qui se résolvent en regardant autrement, jamais contre la montre.\n• Plus de soixante plantes à faire renaître, chacune avec son caractère et sa mélodie.\n• Un herbier dessiné à la main qui se remplit au fil de votre partie, avec les souvenirs des anciens jardiniers.\n• Une bande originale jouée en direct, qui suit vos gestes.",
  "UN MONDE QUI SE SOUVIENT",
  STORY[1],
  "Les habitants aussi changent. Certains vous attendent depuis des années, d’autres ne savent plus pourquoi ils sont là. Leurs histoires se croisent, et la fin de la vôtre dépend de celles que vous aurez pris le temps d’écouter.",
  "JOUEZ À DEUX",
  "Une deuxième personne peut vous rejoindre à tout moment sur le même écran. Chacune tient une lanterne, et certaines portes ne s’ouvrent que si les deux lumières se rencontrent.",
  STORY[2],
  "ACCESSIBILITÉ",
  "• Textes agrandis et contrastes renforcés\n• Aucune action à répéter rapidement\n• Indices progressifs, à demander quand vous voulez",
];
const ARABIC = [
  "انحسر الضباب عن الوادي وحلّ معه الصمت. أنت آخر بستاني في المزرعة: أعد إضاءة البيوت الزجاجية واحدًا تلو الآخر، وأعد الحياة إلى ما اختفى، واكتشف لماذا رحل الجميع.",
  "• أكثر من ستين نبتة، ولكل منها طباعها ولحنها.\n• ألغاز معمارية تُحل بتغيير زاوية النظر، بلا سباق مع الوقت.\n• دفتر مرسوم باليد يمتلئ كلما تقدمت في اللعبة.",
  "لكل نبتة طباعها. بعضها لا يحب إلا المطر، وبعضها يتذكر من زرعه. أصغِ إليها لتفتح دروبًا جديدة وتوقظ آلات قديمة وتلتقي بسكان غريبي الأطوار.",
];
function fakeTrailer(id: string): Trailer | null {
  if (id.startsWith("steam:")) return { kind: "stream", url: "/fictif/bande-annonce.m3u8", poster: fakeCover(`${id}-film`, "shot") };
  return id.startsWith("gog:") ? { kind: "youtube", video_id: "fictif-0000" } : null;
}
function fakeSheet(id: string, title: string, kind: Options["sheet"]): GameDetails {
  const empty = { id, title, description: null, language: null, developer: null, publisher: null, genres: [], genre_codes: [], released: null, screenshots: [], trailer: null };
  if (kind === "empty") return empty;
  if (kind === "partial") return { ...empty, developer: "Atelier Sureau", genres: ["Aventure"] };
  return {
    ...empty,
    description: ({ foreign: FOREIGN, long: LONG, arabic: ARABIC }[kind as string] ?? STORY).join("\n\n"),
    language: { foreign: "en", arabic: "ar" }[kind as string] ?? "fr",
    developer: "Atelier Sureau",
    publisher: "Lanterne Éditions",
    genres: ["Aventure", "Exploration", "Indépendant"],
    released: "2024-03-14",
    trailer: fakeTrailer(id),
    screenshots: Array.from({ length: kind === "no_shots" ? 0 : 6 }, (_, i) => fakeCover(`${id}-${i}`, "shot")),
  };
}

/** Imite `FakeApi` (`crates/fakes`), horloge figée. */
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
    const [store, title, minor] = [STORE_IDS[i % 3]!, `Partie ${i + 1}`, 999 + i * 100];
    history.items.push({
      id: `${store}:partie-${i}`, store, kind: "game", title, base_game: null, cover_url: null, original_price: { minor, currency: "EUR" },
      acquired_at: new Date(now - (i + 10) * 5 * 86_400_000).toISOString(), genre_codes: i % 9 > 6 ? [] : [CODES[i % 9]!], declared: false,
    });
    if (history.saved[0]) history.saved[0].minor += minor;
  }
  if (options.dlc)
    for (const item of [...snapshot.current, ...history.items])
      if (item.store === "steam")
        Object.assign(item, { kind: "dlc", title: "Les Terres du Nord", base_game: { product_ref: "1", title: "Turbo Taupe", is_free: false } });
  if (options.clients) snapshot.clients = options.clients;
  if (options.web) snapshot.settings.open_in = "web";
  if (options.covers)
    for (const item of [...snapshot.current, ...snapshot.upcoming, ...history.items])
      if (!("kind" in item) || item.kind === "game")
        item.cover_url = options.covers === "broken" ? "/absente.png" : fakeCover(item.id, options.covers);

  const wait = (ms = options.delay ?? 0) => new Promise<void>((done) => setTimeout(done, ms));
  const change = (edit: () => void): void => {
    edit();
    // Base illisible : aucun état ne part.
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
    // N'installe rien : la vraie commande ferme l'application, ou répond par une erreur.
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
