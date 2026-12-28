import type { AppSnapshot, OfferView, StoreId } from "../contract/contract";
import { modeOf, needsLogin } from "./text";

/** Increase it when the meaning of “epic.consent” changes: the text will be shown again. */
const VERSION = "2";
const KEY = "razzia.declaration-epic";
export const markConsentShown = (): void => localStorage.setItem(KEY, VERSION);
const shown = (): boolean => localStorage.getItem(KEY) === VERSION;

/**
 * True if the action can connect Epic while the user must first read the declaration in Accounts.
 * Opening a game's page counts too, whatever its state: the user can log in there, and Razzia would then
 * add games on its own.
 */
export function consentFirst(store: StoreId, offer: OfferView | undefined, snapshot: AppSnapshot): boolean {
  if (store !== "epic") return false;
  const state = snapshot.accounts.find((a) => a.store === "epic")?.state;
  if (offer && needsLogin(offer, snapshot)) return state === "disconnected" || !shown();
  return state !== "connected" && modeOf(snapshot.settings, "epic") === "auto" && !shown();
}
