import type { ActionReason, AppSnapshot, Money, OfferView, StoreId } from "../contract/contract";

export const STORES: Record<StoreId, string> = { epic: "Epic", gog: "GOG", steam: "Steam" };

export const money = ({ minor, currency }: Money): string =>
  new Intl.NumberFormat("fr-FR", { style: "currency", currency }).format(minor / 100);

export type ActionText = { what: string; todo: string; button: string };

export function actionText(reason: ActionReason, store: StoreId): ActionText {
  const name = STORES[store];
  switch (reason) {
    case "session_expired":
      return {
        what: `${name} a fermé votre session`,
        todo: "Reconnectez-vous, razzia reprendra au prochain contrôle.",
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
    case "check_possession":
      return {
        what: `${name} n’a pas confirmé l’ajout`,
        todo: "Ouvrez la page et regardez si le jeu est déjà à vous.",
        button: "Vérifier",
      };
    case "marketing_opt_out":
      return {
        what: `${name} vous a abonné à ses e-mails`,
        todo: "Le désabonnement a échoué. Décochez-les dans votre compte.",
        button: `Ouvrir ${name}`,
      };
  }
}

export function stateText(offer: OfferView, snapshot: AppSnapshot): string {
  switch (offer.state) {
    case "detected":
      return "Gratuité à vérifier";
    case "confirmed":
      return snapshot.settings.modes[offer.store] === "auto" ? "Ajout au prochain contrôle" : "À récupérer";
    case "claiming":
      return "Ajout en cours";
    case "acquired":
      return "Récupéré";
    case "already_owned":
      return "Déjà à vous";
    case "action_required":
      return "Action requise";
    case "failed":
      return "Non ajouté";
    case "expired":
      return "Terminé";
  }
}

export function headline(actions: number): string {
  if (actions === 0) return "Tout est à jour";
  if (actions === 1) return "Un jeu attend une action de votre part";
  return `${actions} jeux attendent une action de votre part`;
}
