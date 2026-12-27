import type { AppSnapshot, OfferView } from "../contract/contract";
import { EPIC_CONSENT, modeOf, needsLogin } from "./text";

// Le texte lui-même est gardé : s'il change, il sera montré de nouveau.
const KEY = "razzia.declaration-epic";
export const markConsentShown = (): void => localStorage.setItem(KEY, EPIC_CONSENT);
const shown = (): boolean => localStorage.getItem(KEY) === EPIC_CONSENT;

/**
 * Vrai si l'action peut connecter Epic alors que l'utilisateur doit d'abord lire la déclaration dans Comptes.
 * Ouvrir une offre compte aussi : on peut s'y connecter, et razzia ajouterait ensuite tout seul.
 */
export function consentFirst(offer: OfferView, snapshot: AppSnapshot): boolean {
  if (offer.store !== "epic") return false;
  const state = snapshot.accounts.find((a) => a.store === "epic")?.state;
  if (needsLogin(offer, snapshot)) return state === "disconnected" || !shown();
  return state !== "connected" && modeOf(snapshot.settings, "epic") === "auto" && !shown();
}
