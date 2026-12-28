import type { AppSnapshot, OfferView, StoreId } from "../contract/contract";
import { modeOf, needsLogin } from "./text";

/** À augmenter quand le sens de « epic.consent » change : le texte sera montré de nouveau. */
const VERSION = "2";
const KEY = "razzia.declaration-epic";
export const markConsentShown = (): void => localStorage.setItem(KEY, VERSION);
const shown = (): boolean => localStorage.getItem(KEY) === VERSION;

/**
 * Vrai si l'action peut connecter Epic alors que l'utilisateur doit d'abord lire la déclaration dans Comptes.
 * Ouvrir la page d'un jeu compte aussi, quel que soit son état : on peut s'y connecter, et razzia ajouterait
 * ensuite tout seul.
 */
export function consentFirst(store: StoreId, offer: OfferView | undefined, snapshot: AppSnapshot): boolean {
  if (store !== "epic") return false;
  const state = snapshot.accounts.find((a) => a.store === "epic")?.state;
  if (offer && needsLogin(offer, snapshot)) return state === "disconnected" || !shown();
  return state !== "connected" && modeOf(snapshot.settings, "epic") === "auto" && !shown();
}
