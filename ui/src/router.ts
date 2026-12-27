import { ref } from "vue";

/** Noms figés : l'enveloppe les utilise quand on clique sur une notification. */
export const ROUTES = [
  { name: "accueil", title: "Accueil" },
  { name: "historique", title: "Historique" },
  { name: "comptes", title: "Comptes" },
  { name: "reglages", title: "Réglages" },
] as const;

export type RouteName = (typeof ROUTES)[number]["name"];

export function parseRoute(hash: string): RouteName {
  const name = hash.replace(/^#\/?/, "");
  return ROUTES.find((route) => route.name === name)?.name ?? "accueil";
}

export const route = ref<RouteName>(parseRoute(location.hash));
addEventListener("hashchange", () => (route.value = parseRoute(location.hash)));
