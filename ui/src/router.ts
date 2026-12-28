import { nextTick, ref } from "vue";

/** Fixed names: the shell uses them when a notification is clicked. */
export const ROUTES = [{ name: "home" }, { name: "history" }, { name: "accounts" }, { name: "settings" }] as const;
export type RouteName = (typeof ROUTES)[number]["name"];

export function parseRoute(hash: string): RouteName {
  const name = hash.replace(/^#\/?/, "");
  return ROUTES.find((route) => route.name === name)?.name ?? "home";
}
/** `#/game/<id>`: a game's page, on top of the screen it was opened from. */
export function parseGame(hash: string): string | null {
  const id = /^#\/game\/(.+)$/.exec(hash)?.[1];
  try {
    return id ? decodeURIComponent(id) : null;
  } catch {
    return null;
  }
}
export const gameHref = (id: string): string => `#/game/${encodeURIComponent(id)}`;

export const route = ref<RouteName>(parseRoute(location.hash));
export const game = ref<string | null>(parseGame(location.hash));
/** Opened from the application: going back returns to the same place. */
let entered = false;

function apply(): void {
  const id = parseGame(location.hash);
  if (id === null) route.value = parseRoute(location.hash);
  entered = id !== null && (entered || game.value === null);
  game.value = id;
}

const cardOf = (id: string): HTMLElement | null => document.querySelector<HTMLElement>(`[data-game="${CSS.escape(id)}"] .cover`);

/** The cover travels between its card and the game page. */
async function travel(id: string): Promise<void> {
  const opening = game.value === null;
  const name = (on: boolean): void => void cardOf(id)?.style.setProperty("view-transition-name", on ? "cover" : "none");
  if (opening) name(true);
  const transition = document.startViewTransition(async () => {
    name(false);
    apply();
    await nextTick();
    if (!opening) name(true);
  });
  await transition.finished.catch(() => {});
  name(false);
}

addEventListener("hashchange", () => {
  const next = parseGame(location.hash);
  const moving = (next === null) !== (game.value === null) && (next !== null || parseRoute(location.hash) === route.value);
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (moving && !calm && "startViewTransition" in document) void travel((next ?? game.value)!);
  else apply();
});

export function closeGame(): void {
  if (entered) history.back();
  else location.hash = `#/${route.value}`;
}
