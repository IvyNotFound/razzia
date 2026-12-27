import type {
  AccountState,
  ActionReason,
  ApiError,
  AppSnapshot,
  FailureReason,
  Money,
  OfferView,
  Settings,
  StoreId,
  StoreMode,
} from "../contract/contract";
import { clock, isToday, moment, past } from "./time";

export const STORES: Record<StoreId, { name: string; from: string }> = {
  epic: { name: "Epic", from: "d’Epic" },
  gog: { name: "GOG", from: "de GOG" },
  steam: { name: "Steam", from: "de Steam" },
};

export const MODES: Record<StoreMode, string> = {
  auto: "Automatique",
  notify: "Notification seule",
  off: "Désactivée",
};

/** Le dernier bouton d'Epic vaut déclaration : l'utilisateur doit savoir ce que razzia affirme pour lui. */
export const EPIC_CONSENT =
  "En mode automatique, razzia confirme pour vous que vous avez plus de 18\u00a0ans, accepte le contrat de licence d’Epic et la renonciation au droit de rétractation, uniquement pour des jeux à 0\u00a0€. Sinon, choisissez «\u00a0Notification seule\u00a0».";

/** Steam interdit l'automatisation : ni connexion ni ajout automatique en v1. */
export const canLogin = (store: StoreId): boolean => store !== "steam";
export const modesFor = (store: StoreId): StoreMode[] => (canLogin(store) ? ["auto", "notify", "off"] : ["notify", "off"]);
export const modeOf = ({ modes }: Settings, store: StoreId): StoreMode =>
  modes[store] === "auto" && !canLogin(store) ? "notify" : modes[store];

export const money = ({ minor, currency }: Money): string =>
  new Intl.NumberFormat("fr-FR", { style: "currency", currency }).format(minor / 100);

export const total = (saved: Money[]): string => saved.map(money).join(" + ");

export const titleOf = (offer: OfferView): string => (offer.kind === "mystery" ? "Jeu mystère" : offer.title);

/** Ce qui s'est passé, puis quoi faire. */
export type Message = { what: string; todo: string };

export function actionText(reason: ActionReason, store: StoreId, mode: StoreMode): Message & { button: string } {
  const { name } = STORES[store];
  switch (reason) {
    case "session_expired":
      return {
        what: `${name} a fermé votre session`,
        todo:
          mode === "auto"
            ? "Reconnectez-vous, razzia reprendra ensuite."
            : "Reconnectez-vous pour que razzia reconnaisse les jeux que vous avez déjà.",
        button: "Se reconnecter",
      };
    case "captcha":
      return {
        what: `${name} demande une vérification anti-robot`,
        todo: "Ouvrez la page, passez la vérification et terminez l’ajout.",
        button: `Ouvrir ${name}`,
      };
    case "two_factor":
      return {
        what: `${name} demande un code de sécurité`,
        todo: "Ouvrez la page, saisissez le code reçu et terminez l’ajout.",
        button: `Ouvrir ${name}`,
      };
    case "accept_terms":
      return {
        what: `${name} demande d’accepter un texte`,
        todo: "razzia ne le reconnaît pas et s’est arrêté. Ouvrez la page, lisez-le, puis terminez l’ajout si vous êtes d’accord.",
        button: `Ouvrir ${name}`,
      };
    case "check_possession":
      return {
        what: `${name} n’a pas confirmé l’ajout`,
        todo: "Ouvrez la page et regardez si le jeu est déjà à vous.",
        button: "Vérifier",
      };
    case "marketing_opt_out":
      return {
        what: `Le jeu est à vous, mais ${name} vous a abonné à ses e-mails`,
        todo: `razzia n’a pas pu vous désabonner. Décochez-les dans les réglages de votre compte ${name}.`,
        button: `Ouvrir ${name}`,
      };
  }
}

/** `open` : ouvrir la page peut aider. */
export function failureText(reason: FailureReason, store: StoreId): Message & { open: boolean } {
  const { name, from } = STORES[store];
  switch (reason) {
    case "total_unreadable":
      return {
        what: "Le total de la commande était illisible",
        todo: "razzia s’est arrêté, rien n’a été payé. Ajoutez le jeu vous-même si la page affiche bien 0.",
        open: true,
      };
    case "total_not_zero":
      return {
        what: "Le total de la commande n’était pas de 0",
        todo: "razzia a abandonné, rien n’a été payé. Vérifiez le prix sur la page avant tout ajout.",
        open: true,
      };
    case "proof_mismatch":
      return {
        what: `Les pages ${from} ne désignent pas le même cadeau`,
        todo: "Par prudence, rien n’a été ajouté. Vérifiez l’offre sur la page.",
        open: true,
      };
    case "not_free_to_keep":
      return {
        what: "Ce jeu n’est pas à conserver",
        todo: "C’est un essai, une démo ou un contenu additionnel. Vous n’avez rien à faire.",
        open: false,
      };
    case "unavailable":
      return {
        what: "L’offre n’est plus disponible",
        todo: `${name} l’a retirée ou ne la propose pas dans votre pays. Vous n’avez rien à faire.`,
        open: false,
      };
    case "network":
      return {
        what: "La connexion a été coupée",
        todo: "razzia réessaiera au prochain contrôle. Vous pouvez aussi ajouter le jeu vous-même.",
        open: true,
      };
    case "store_changed":
      return {
        what: `La page ${from} a changé`,
        todo: "razzia ne la reconnaît plus et préfère s’arrêter. Ajoutez le jeu vous-même.",
        open: true,
      };
    case "internal":
      return {
        what: "razzia a rencontré une erreur",
        todo: "Un nouvel essai aura lieu au prochain contrôle. Vous pouvez aussi ajouter le jeu vous-même.",
        open: true,
      };
  }
}

export function apiErrorText(error: ApiError): Message {
  switch (error) {
    case "offline":
      return { what: "Pas de connexion à internet", todo: "Vérifiez votre réseau, puis recommencez." };
    case "busy":
      return {
        what: "Une opération est déjà en cours",
        todo: "Réessayez dans un instant. Si une fenêtre de boutique est ouverte, fermez-la d’abord.",
      };
    case "unknown_offer":
      return { what: "Cette offre n’existe plus", todo: "Lancez un contrôle pour mettre la liste à jour." };
    case "invalid_settings":
      return {
        what: "Ce réglage a été refusé",
        todo: "Vos réglages précédents sont conservés. Choisissez une autre valeur.",
      };
    case "closed_by_user":
      return {
        what: "La fenêtre a été fermée avant la fin",
        todo: "L’opération n’est pas terminée. Recommencez quand vous voulez.",
      };
    case "login_refused":
      return {
        what: "La connexion a été refusée dans cette fenêtre",
        todo: "Cela arrive avec le bouton Google. Connectez-vous plutôt avec l’e-mail et le mot de passe de la boutique.",
      };
    case "store_changed":
      return {
        what: "La page de la boutique a changé",
        todo: "razzia ne la reconnaît plus et préfère s’arrêter. Passez par le site de la boutique en attendant une mise à jour.",
      };
    case "storage":
      return {
        what: "Les données de razzia sont illisibles",
        todo: "Vérifiez qu’il reste de la place sur le disque, puis redémarrez razzia.",
      };
    case "internal":
      return { what: "razzia a rencontré une erreur", todo: "Recommencez. Si elle revient, redémarrez razzia." };
  }
}

export function accountText(state: AccountState, store: StoreId, mode: StoreMode): Message {
  const { name } = STORES[store];
  switch (state) {
    case "connected":
      return { what: "Connecté", todo: "" };
    case "disconnected":
      return {
        what: "Non connecté",
        todo: {
          auto: `Connectez-vous pour que razzia ajoute les jeux offerts par ${name}.`,
          notify: "Connectez-vous pour que razzia reconnaisse les jeux que vous avez déjà.",
          off: `${name} est désactivé dans les réglages.`,
        }[mode],
      };
    case "expired":
      return { what: "Session fermée par la boutique", todo: {
          auto: "Reconnectez-vous pour que les ajouts reprennent.",
          notify: "Reconnectez-vous pour que razzia reconnaisse les jeux que vous avez déjà.",
          off: `${name} est désactivé dans les réglages.`,
        }[mode],
      };
    case "unknown":
      return { what: "État inconnu", todo: `${name} n’a pas répondu. razzia vérifiera au prochain contrôle.` };
  }
}

export type StatusIcon = "check" | "clock" | "spin";

/** État d'une offre qui ne demande rien à l'utilisateur. */
export function statusText(offer: OfferView, snapshot: AppSnapshot): { icon: StatusIcon; text: string } {
  const { name } = STORES[offer.store];
  switch (offer.state) {
    case "detected":
      return { icon: "clock", text: "Gratuité à vérifier" };
    case "confirmed": {
      if (modeOf(snapshot.settings, offer.store) === "off") return { icon: "clock", text: `${name} est désactivé` };
      if (snapshot.dry_run) return { icon: "clock", text: "Prêt, pas d’ajout en simulation" };
      if (snapshot.phase === "paused") return { icon: "clock", text: "Ajout après la reprise" };
      if (snapshot.phase === "offline") return { icon: "clock", text: "Ajout au retour d’internet" };
      return { icon: "clock", text: "Ajout au prochain contrôle" };
    }
    case "claiming":
      return { icon: "spin", text: "Ajout en cours" };
    case "acquired":
      return { icon: "check", text: "Récupéré" };
    case "already_owned":
      return { icon: "check", text: "Déjà à vous" };
    case "action_required":
      return { icon: "clock", text: "Action requise" };
    case "failed":
      return { icon: "clock", text: "Non ajouté" };
    case "expired":
      return { icon: "clock", text: "Terminé" };
  }
}

/** Mode « notification seule » : le jeu est confirmé, l'utilisateur l'ajoute lui-même. */
export const isManual = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  (offer.state === "confirmed" && modeOf(snapshot.settings, offer.store) === "notify") ||
  (offer.action === "session_expired" && !canLogin(offer.store));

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
  (offer.action === "session_expired" && canLogin(offer.store)) || lacksAccount(offer, snapshot);

export const needsUser = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  offer.action !== null || isManual(offer, snapshot) || lacksAccount(offer, snapshot);

/** Là où razzia ne peut pas voir le jeu arriver, l'utilisateur peut le déclarer. */
export function canDeclare(offer: OfferView, snapshot: AppSnapshot): boolean {
  if (offer.kind === "mystery" || offer.action === "marketing_opt_out") return false;
  if (!["detected", "confirmed", "action_required", "failed"].includes(offer.state)) return false;
  const account = snapshot.accounts.find((a) => a.store === offer.store)?.state;
  return modeOf(snapshot.settings, offer.store) === "notify" || account !== "connected";
}

export function taskText(offer: OfferView, snapshot: AppSnapshot): Message & { button: string } {
  if (offer.action && !isManual(offer, snapshot)) return actionText(offer.action, offer.store, modeOf(snapshot.settings, offer.store));
  const { name } = STORES[offer.store];
  if (lacksAccount(offer, snapshot))
    return {
      what: `${name} n’est pas connecté, ce jeu ne sera pas ajouté`,
      todo: `Connectez-vous pour que razzia l’ajoute, ou désactivez ${name} dans les réglages.`,
      button: "Se connecter",
    };
  return {
    what: `Gratuit sur ${name}, à vous de l’ajouter`,
    todo: "Ouvrez la page et ajoutez-le à votre compte.",
    button: `Ouvrir ${name}`,
  };
}

function nextCheck(snapshot: AppSnapshot, now: number): string {
  const next = snapshot.next_check_at;
  if (next === null) return snapshot.last_check_at === null ? "razzia le lancera dès que possible" : "Aucun contrôle prévu";
  if (Date.parse(next) <= now) return "Contrôle imminent";
  return `Prochain contrôle ${isToday(next, now) ? `à ${clock(next)}` : moment(next, now)}`;
}

/** Boutiques suivies dont la session est fermée. */
export const expiredStores = ({ accounts, settings }: AppSnapshot): StoreId[] =>
  accounts.filter((a) => canLogin(a.store) && a.state === "expired" && settings.modes[a.store] !== "off").map((a) => a.store);

export const noAccount = ({ accounts }: AppSnapshot): boolean =>
  accounts.every((a) => !canLogin(a.store) || a.state === "disconnected");

function accountsTitle(snapshot: AppSnapshot): string | null {
  const expired = expiredStores(snapshot);
  if (expired.length > 1) return `${expired.length} boutiques à reconnecter`;
  if (expired[0]) return `${STORES[expired[0]].name} est à reconnecter`;
  return noAccount(snapshot) ? "Aucune boutique connectée" : null;
}

function tasksTitle(snapshot: AppSnapshot): string | null {
  const tasks = snapshot.current.filter((o) => needsUser(o, snapshot));
  const n = tasks.length;
  if (n === 0) return null;
  if (tasks.every((o) => isManual(o, snapshot)))
    return n === 1 ? "Un jeu à récupérer vous-même" : `${n} jeux à récupérer vous-même`;
  return n === 1 ? "Un jeu attend une action de votre part" : `${n} jeux attendent une action de votre part`;
}

/** Échecs que l'utilisateur peut encore rattraper. */
function failuresTitle(snapshot: AppSnapshot): string | null {
  const n = snapshot.current.filter((o) => o.failure && failureText(o.failure, o.store).open).length;
  if (n === 0) return null;
  return n === 1 ? "Un jeu n’a pas été ajouté" : `${n} jeux n’ont pas été ajoutés`;
}

/** L'état de razzia en une phrase, sa suite, et ce que la phase ferait oublier. */
export function headline(snapshot: AppSnapshot, now: number): { title: string; detail: string; more: string[] } {
  const last = snapshot.last_check_at;
  const tasks = tasksTitle(snapshot);
  const waiting = tasks ? [tasks] : [];
  const stopped = [...waiting, last ? `Dernier contrôle ${past(last, now)}` : "Aucun contrôle pour l’instant"];
  switch (snapshot.phase) {
    case "checking":
      return { title: "Contrôle en cours", detail: "razzia interroge les boutiques", more: waiting };
    case "claiming": {
      const offer = snapshot.current.find((o) => o.state === "claiming");
      return { title: "Ajout en cours", detail: offer ? `${titleOf(offer)}, sur ${STORES[offer.store].name}` : "", more: waiting };
    }
    case "paused":
      return { title: "En pause", detail: "Aucun contrôle ni ajout avant la reprise", more: stopped };
    case "offline":
      return { title: "Hors ligne", detail: "razzia reprendra au retour d’internet", more: stopped };
    case "idle": {
      const title =
        tasks ??
        failuresTitle(snapshot) ??
        accountsTitle(snapshot) ??
        (last === null ? "Premier contrôle à venir" : null) ??
        (snapshot.failing_stores.length > 0 ? "Dernier contrôle incomplet" : "Tout est à jour");
      return { title, detail: nextCheck(snapshot, now), more: [] };
    }
  }
}
