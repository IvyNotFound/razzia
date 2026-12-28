import type { AppSnapshot } from "../contract/contract";
import type { RouteName } from "../router";
import { canRetry, expiredStores, isManual, needsUser, noAccount } from "./text";

export type Pose =
  | "your_turn" | "adding" | "collection" | "unplugged" | "sorry" | "asleep" | "mystery" | "waiting" | "paused"
  | "lost" | "pointing" | "hurrying" | "searching" | "thinking" | "laughing" | "verifying"
  // Larger images, made for the tutorial
  | "welcome" | "hiding_eyes" | "connected" | "clock" | "ready" | "warning" | "refusing_ads";

const DAY = 86_400_000;

/** How the raccoon reacts to the state of Razzia. */
export function statePose(snapshot: AppSnapshot, now: number): Pose {
  switch (snapshot.phase) {
    case "checking":
      return "waiting";
    case "claiming":
      return "adding";
    case "paused":
      return "paused";
    case "offline":
      return "unplugged";
    case "idle": {
      const { current, upcoming } = snapshot;
      const tasks = current.filter((o) => needsUser(o, snapshot));
      if (tasks.some((o) => o.action !== "marketing_opt_out" && isSoon(o.ends_at, now))) return "hurrying";
      if (tasks.length > 0) return tasks.every((o) => isManual(o, snapshot)) ? "your_turn" : "pointing";
      if (current.some(canRetry)) return "sorry";
      if (expiredStores(snapshot).length > 0 || noAccount(snapshot)) return "pointing";
      if (snapshot.failing_stores.length > 0) return "lost";
      if (current.length === 0 && upcoming.some((o) => o.kind === "mystery")) return "mystery";
      return "asleep";
    }
  }
}

function isSoon(end: string | null, now: number): boolean {
  const left = end === null ? Infinity : Date.parse(end) - now;
  return left > 0 && left < DAY;
}

/** The side panel pose while a game page is open: it looks at the game with you. */
export function readingPose(snapshot: AppSnapshot, now: number): Pose {
  const pose = statePose(snapshot, now);
  return pose === "asleep" ? "searching" : pose;
}

/** The side panel pose. `null`: the screen already shows a large raccoon, and one is enough. */
export function panelPose(route: RouteName, snapshot: AppSnapshot, now: number, items: number | null): Pose | null {
  if (route === "history" && !items) return null;
  if (route === "home" && snapshot.current.length + snapshot.upcoming.length === 0) return null;
  const pose = statePose(snapshot, now);
  // What is happening matters more than the place.
  if (pose !== "asleep") return pose;
  return { home: "asleep", history: "collection", accounts: "connected", settings: "thinking" }[route] as Pose;
}
