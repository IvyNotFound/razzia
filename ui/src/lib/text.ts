import { perLocale, t } from "../i18n";
import type {
  AccountState,
  ActionReason,
  ApiError,
  AppSnapshot,
  FailureReason,
  Money,
  OfferKind,
  OfferView,
  Settings,
  StoreId,
  StoreMode,
} from "../contract/contract";
import { moment } from "./time";

export const STORES: Record<StoreId, string> = { epic: "Epic", gog: "GOG", steam: "Steam" };
export const STORE_IDS = Object.keys(STORES) as StoreId[];

export const MODES: StoreMode[] = ["auto", "notify", "off"];
export const modeOf = ({ modes }: Settings, store: StoreId): StoreMode => modes[store];
/** Steam ne se connecte que si l'utilisateur a choisi l'ajout automatique, contraire à ses conditions. */
export const canLogin = (store: StoreId, settings: Settings): boolean => store !== "steam" || settings.modes.steam === "auto";

const moneyFormat = perLocale((tag) => {
  const known = new Map<string, Intl.NumberFormat>();
  return (currency: string): Intl.NumberFormat => {
    const format = known.get(currency) ?? new Intl.NumberFormat(tag, { style: "currency", currency });
    known.set(currency, format);
    return format;
  };
});
export const money = ({ minor, currency }: Money): string => moneyFormat()(currency).format(minor / 100);

export const total = (saved: Money[]): string => saved.map(money).join(" + ");

/** Mémoire de razzia fenêtre fermée, mesurée sur la version livrée. À corriger ici seulement. */
const IDLE_MEGABYTES = 3;
const megabytes = perLocale((tag) => new Intl.NumberFormat(tag, { style: "unit", unit: "megabyte", unitDisplay: "short" }));
export const idleMemory = (): string => megabytes().format(IDLE_MEGABYTES);

const listFormat = perLocale((tag) => new Intl.ListFormat(tag));
/** « Epic et GOG ». */
export const storeList = (stores: StoreId[]): string => listFormat().format(stores.map((store) => STORES[store]));

type Counted = { kind: OfferKind }[];
/** « 2 jeux et 1 DLC » : un DLC n'est jamais appelé « jeu ». */
export function quantity(items: Counted): string {
  const dlc = items.filter((item) => item.kind === "dlc").length;
  const games = items.length - dlc;
  // Le nombre ne quitte pas son nom en fin de ligne.
  const parts = [...(games ? [t("note.games", { n: games })] : []), ...(dlc ? [t("note.dlc", { n: dlc })] : [])];
  return listFormat().format(parts.map((part) => part.replace(/ /g, "\u00a0")));
}
/** Des jeux seuls ont leur phrase ; avec un DLC, un libellé puis le détail, sans rien à accorder. */
const counted = (key: "state.tasks" | "state.manual" | "state.failures", items: Counted): string =>
  items.some((item) => item.kind === "dlc") ? t(`${key}.items`, { items: quantity(items) }) : t(key, { n: items.length });

export const titleOf = (offer: OfferView): string => (offer.kind === "mystery" ? t("home.mystery") : offer.title);

/** Ce qui s'est passé, puis quoi faire. */
export type Message = { what: string; todo: string };

export function actionText(reason: ActionReason, id: StoreId, mode: StoreMode): Message & { button: string } {
  const store = STORES[id];
  const knows = reason === "session_expired" && mode !== "auto";
  const buttons: Partial<Record<ActionReason, string>> = { session_expired: t("button.relogin"), check_possession: t("button.verify") };
  return {
    what: t(`action.${reason}.what`, { store }),
    todo: knows ? t("accounts.expired.notify") : t(`action.${reason}.todo`, { store }),
    button: buttons[reason] ?? t("button.open", { store }),
  };
}

/** Ouvrir la page peut aider. */
const OPENS: Record<FailureReason, boolean> = {
  total_unreadable: true,
  total_not_zero: true,
  proof_mismatch: true,
  not_free_to_keep: false,
  unavailable: false,
  network: true,
  store_changed: true,
  internal: true,
};
export const canRetry = (offer: OfferView): boolean => offer.failure !== null && OPENS[offer.failure];
export const failureText = (reason: FailureReason, id: StoreId): Message => ({
  what: t(`failure.${reason}.what`, { store: STORES[id] }),
  todo: t(`failure.${reason}.todo`, { store: STORES[id] }),
});

export const apiErrorText = (error: ApiError | "unchanged" | "unseen" | "github"): Message => ({
  what: t(`error.${error}.what`),
  todo: t(`error.${error}.todo`, { owned: t("button.owned") }),
});

export function accountText(state: AccountState, id: StoreId, mode: StoreMode): Message {
  const store = STORES[id];
  const what = t(`accounts.${state}`);
  if (state === "connected") return { what, todo: "" };
  if (state === "unknown") return { what, todo: t("accounts.unknown.todo", { store }) };
  return { what, todo: mode === "off" ? t("accounts.off", { store }) : t(`accounts.${state}.${mode}`, { store }) };
}

export type StatusIcon = "check" | "clock" | "spin";

/** État d'une offre qui ne demande rien à l'utilisateur. */
export function statusText(offer: OfferView, snapshot: AppSnapshot): { icon: StatusIcon; text: string } {
  const { state } = offer;
  if (state === "acquired" || state === "already_owned") return { icon: "check", text: t(`status.${state}`) };
  if (state === "claiming") return { icon: "spin", text: t("status.claiming") };
  if (state !== "confirmed") return { icon: "clock", text: t(`status.${state}`) };
  if (modeOf(snapshot.settings, offer.store) === "off")
    return { icon: "clock", text: t("status.store_off", { store: STORES[offer.store] }) };
  const when = snapshot.dry_run
    ? "simulation"
    : snapshot.phase === "paused"
      ? "after_pause"
      : snapshot.phase === "offline"
        ? "after_offline"
        : "next_check";
  return { icon: "clock", text: t(`status.${when}`) };
}

/** Mode « notification seule » : le jeu est confirmé, l'utilisateur l'ajoute lui-même. */
export const isManual = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  (offer.state === "confirmed" && modeOf(snapshot.settings, offer.store) === "notify") ||
  (offer.action === "session_expired" && !canLogin(offer.store, snapshot.settings));

/** Sans connexion, un jeu confirmé en mode automatique ne sera jamais ajouté. */
function lacksAccount(offer: OfferView, snapshot: AppSnapshot): boolean {
  const account = snapshot.accounts.find((a) => a.store === offer.store)?.state;
  return (
    offer.state === "confirmed" &&
    modeOf(snapshot.settings, offer.store) === "auto" &&
    (account === "disconnected" || account === "expired")
  );
}

export const needsLogin = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  (offer.action === "session_expired" && canLogin(offer.store, snapshot.settings)) || lacksAccount(offer, snapshot);

export const needsUser = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  offer.action !== null || isManual(offer, snapshot) || lacksAccount(offer, snapshot);

/** Là où razzia ne peut pas voir le jeu arriver, l'utilisateur peut le déclarer. */
export function canDeclare(offer: OfferView, snapshot: AppSnapshot): boolean {
  if (offer.kind === "mystery" || offer.action === "marketing_opt_out") return false;
  if (!["detected", "confirmed", "action_required", "failed"].includes(offer.state)) return false;
  const account = snapshot.accounts.find((a) => a.store === offer.store)?.state;
  return modeOf(snapshot.settings, offer.store) === "notify" || account !== "connected";
}

/**
 * Une offre à traiter ou en échec peut être masquée. Pas s'il suffit de se connecter : le jeu serait perdu.
 * Ni pour un abonnement à retirer : le jeu est déjà acquis, et Razzia cesserait d'essayer de le retirer.
 */
export const canHide = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  offer.kind !== "mystery" && offer.action !== "marketing_opt_out" && (offer.state === "failed" || needsUser(offer, snapshot)) && !needsLogin(offer, snapshot);

/**
 * Vrai si le jeu s'ouvrira dans le logiciel de sa boutique. Même règle que le moteur (`shown_in_client`) :
 * ce que razzia doit relire après la visite reste dans sa fenêtre.
 */
export function opensInClient(game: { store: StoreId; kind: OfferKind; offer?: OfferView | undefined; upcoming?: boolean }, snapshot: AppSnapshot): boolean {
  const { settings, clients } = snapshot;
  if (settings.open_in !== "client" || game.kind === "mystery" || !clients.includes(game.store)) return false;
  if (game.upcoming || (game.store === "steam" && modeOf(settings, "steam") !== "auto")) return true;
  const { offer } = game;
  return !offer || (["acquired", "already_owned"].includes(offer.state) && offer.action !== "marketing_opt_out");
}

export function taskText(offer: OfferView, snapshot: AppSnapshot): Message & { button: string } {
  if (offer.action && !isManual(offer, snapshot)) return actionText(offer.action, offer.store, modeOf(snapshot.settings, offer.store));
  const store = STORES[offer.store];
  if (lacksAccount(offer, snapshot))
    return { what: t("task.no_account.what", { store }), todo: t("task.no_account.todo", { store }), button: t("button.login") };
  if (opensInClient({ ...offer, offer }, snapshot))
    return { what: t("task.client.what", { store }), todo: t("task.client.todo", { store }), button: t("button.open_client", { store }) };
  return { what: t("task.manual.what", { store }), todo: t("task.manual.todo"), button: t("button.open", { store }) };
}

function nextCheck(snapshot: AppSnapshot, now: number): string {
  const next = snapshot.next_check_at;
  if (next === null) return t(snapshot.last_check_at === null ? "check.first" : "check.none_planned");
  return Date.parse(next) <= now ? t("check.soon") : t("check.next", { when: moment(next, now) });
}

/** Boutiques suivies dont la session est fermée. */
export const expiredStores = ({ accounts, settings }: AppSnapshot): StoreId[] =>
  accounts.filter((a) => canLogin(a.store, settings) && a.state === "expired" && settings.modes[a.store] !== "off").map((a) => a.store);

export const noAccount = ({ accounts, settings }: AppSnapshot): boolean =>
  accounts.every((a) => a.state === "disconnected" || (a.state !== "connected" && !canLogin(a.store, settings)));

function accountsTitle(snapshot: AppSnapshot): string | null {
  const expired = expiredStores(snapshot);
  if (expired.length > 1) return t("state.relogins", { n: expired.length });
  if (expired[0]) return t("state.relogin", { store: STORES[expired[0]] });
  return noAccount(snapshot) ? t("state.no_account") : null;
}

function tasksTitle(snapshot: AppSnapshot): string | null {
  const tasks = snapshot.current.filter((o) => needsUser(o, snapshot));
  if (tasks.length === 0) return null;
  return counted(tasks.every((o) => isManual(o, snapshot)) ? "state.manual" : "state.tasks", tasks);
}

/** Échecs que l'utilisateur peut encore rattraper. */
function failuresTitle(snapshot: AppSnapshot): string | null {
  const failures = snapshot.current.filter(canRetry);
  return failures.length === 0 ? null : counted("state.failures", failures);
}

/** L'état de razzia en une phrase, sa suite, et ce que la phase ferait oublier. */
export function headline(snapshot: AppSnapshot, now: number): { title: string; detail: string; more: string[] } {
  const { phase, last_check_at: last } = snapshot;
  const tasks = tasksTitle(snapshot);
  const waiting = tasks ? [tasks] : [];
  switch (phase) {
    case "checking":
      return { title: t("state.checking"), detail: t("state.checking.detail"), more: waiting };
    case "claiming": {
      const offer = snapshot.current.find((o) => o.state === "claiming");
      const detail = offer ? t("state.claiming.detail", { title: titleOf(offer), store: STORES[offer.store] }) : "";
      return { title: t("state.claiming"), detail, more: waiting };
    }
    case "paused":
    case "offline":
      return {
        title: t(`state.${phase}`),
        detail: t(`state.${phase}.detail`),
        more: [...waiting, last ? t("check.last", { when: moment(last, now) }) : t("check.none_yet")],
      };
    case "idle": {
      const quiet = last === null ? "state.first" : snapshot.failing_stores.length > 0 ? "state.partial" : "state.fine";
      // « Tout est à jour » ne doit pas cacher une boutique où razzia ne peut rien ajouter.
      const idle = noAccount(snapshot) ? [] : snapshot.accounts.filter((a) => canLogin(a.store, snapshot.settings) && a.state === "disconnected" && modeOf(snapshot.settings, a.store) === "auto");
      const more = idle.map((a) => t("state.unlinked", { store: STORES[a.store] }));
      return { title: tasks ?? failuresTitle(snapshot) ?? accountsTitle(snapshot) ?? t(quiet), detail: nextCheck(snapshot, now), more };
    }
  }
}
