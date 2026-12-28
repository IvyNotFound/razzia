import type { AppSnapshot, OfferView, StoreId } from "../contract/contract";
import { app, login, openOffer } from "../store";
import { consentFirst } from "./consent";
import { needsLogin } from "./text";

/** An offer's action is in progress: its window is open. */
export const waiting = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  app.pending.has(needsLogin(offer, snapshot) ? `login:${offer.store}` : `open:${offer.id}`);

/** An offer's main button: log in, or open its page. */
export function act(offer: OfferView, snapshot: AppSnapshot): void {
  if (waiting(offer, snapshot)) return;
  if (consentFirst(offer.store, offer, snapshot)) location.hash = "#/accounts";
  else void (needsLogin(offer, snapshot) ? login(offer.store) : openOffer(offer.id));
}
/** A game that needs nothing: just look at it. In the store's client, Razzia connects nothing. */
export function visit(id: string, store: StoreId, inClient: boolean, snapshot: AppSnapshot): void {
  if (!inClient && consentFirst(store, undefined, snapshot)) location.hash = "#/accounts";
  else void openOffer(id);
}
