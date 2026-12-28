import type { AppSnapshot } from "../contract/contract";
import type { RouteName } from "../router";
import { canRetry, expiredStores, isManual, needsUser, noAccount } from "./text";

export type Pose =
  | "a_toi" | "ajout" | "collection" | "debranche" | "desole" | "dort" | "mystere" | "patiente" | "pause"
  | "perdu" | "pointe" | "presse" | "recherche" | "reflechit" | "rigole" | "verification"
  // Images plus grandes, faites pour le tutoriel
  | "bienvenue" | "cache_yeux" | "connecte" | "horloge" | "pret" | "previent" | "refuse_pub";

const DAY = 86_400_000;

/** Ce que l'état de razzia inspire au raton. */
export function statePose(snapshot: AppSnapshot, now: number): Pose {
  switch (snapshot.phase) {
    case "checking":
      return "patiente";
    case "claiming":
      return "ajout";
    case "paused":
      return "pause";
    case "offline":
      return "debranche";
    case "idle": {
      const { current, upcoming } = snapshot;
      const tasks = current.filter((o) => needsUser(o, snapshot));
      if (tasks.some((o) => o.action !== "marketing_opt_out" && isSoon(o.ends_at, now))) return "presse";
      if (tasks.length > 0) return tasks.every((o) => isManual(o, snapshot)) ? "a_toi" : "pointe";
      if (current.some(canRetry)) return "desole";
      if (expiredStores(snapshot).length > 0 || noAccount(snapshot)) return "pointe";
      if (snapshot.failing_stores.length > 0) return "perdu";
      if (current.length === 0 && upcoming.some((o) => o.kind === "mystery")) return "mystere";
      return "dort";
    }
  }
}

function isSoon(end: string | null, now: number): boolean {
  const left = end === null ? Infinity : Date.parse(end) - now;
  return left > 0 && left < DAY;
}

/** La pose du volet pendant la lecture d'une fiche : il examine le jeu avec vous. */
export function readingPose(snapshot: AppSnapshot, now: number): Pose {
  const pose = statePose(snapshot, now);
  return pose === "dort" ? "recherche" : pose;
}

/** La pose du volet gauche. `null` : l'écran montre déjà le raton en grand, un seul suffit. */
export function panelPose(route: RouteName, snapshot: AppSnapshot, now: number, items: number | null): Pose | null {
  if (route === "historique" && !items) return null;
  if (route === "accueil" && snapshot.current.length + snapshot.upcoming.length === 0) return null;
  const pose = statePose(snapshot, now);
  // Ce qui se passe compte plus que le lieu.
  if (pose !== "dort") return pose;
  return { accueil: "dort", historique: "collection", comptes: "connecte", reglages: "reflechit" }[route] as Pose;
}
