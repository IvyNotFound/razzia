import type { AppSnapshot, OfferView } from "../contract/contract";
import { app, login, openOffer } from "../store";
import { consentFirst } from "./consent";
import { needsLogin } from "./text";

/** L'action d'une offre est en cours : sa fenêtre est ouverte. */
export const waiting = (offer: OfferView, snapshot: AppSnapshot): boolean =>
  app.pending.has(needsLogin(offer, snapshot) ? `login:${offer.store}` : `open:${offer.id}`);

/** Le bouton principal d'une offre : se connecter, ou ouvrir sa page. */
export function act(offer: OfferView, snapshot: AppSnapshot): void {
  if (waiting(offer, snapshot)) return;
  if (consentFirst(offer, snapshot)) location.hash = "#/comptes";
  else void (needsLogin(offer, snapshot) ? login(offer.store) : openOffer(offer.id));
}
