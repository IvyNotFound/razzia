import type { AppSnapshot, OfferView, StoreId } from "../contract/contract";
import { app, login, openOffer } from "../store";
import { consentFirst } from "./consent";
import { needsLogin } from "./text";

/** L'action d'une offre est en cours : sa fenêtre est ouverte. */
export const waiting = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  app.pending.has(needsLogin(offer, snapshot) ? `login:${offer.store}` : `open:${offer.id}`);

/** Le bouton principal d'une offre : se connecter, ou ouvrir sa page. */
export function act(offer: OfferView, snapshot: AppSnapshot): void {
  if (waiting(offer, snapshot)) return;
  if (consentFirst(offer.store, offer, snapshot)) location.hash = "#/comptes";
  else void (needsLogin(offer, snapshot) ? login(offer.store) : openOffer(offer.id));
}
/** Un jeu qui n'attend rien : seulement le regarder. Dans le logiciel de la boutique, razzia ne connecte rien. */
export function visit(id: string, store: StoreId, inClient: boolean, snapshot: AppSnapshot): void {
  if (!inClient && consentFirst(store, undefined, snapshot)) location.hash = "#/comptes";
  else void openOffer(id);
}
