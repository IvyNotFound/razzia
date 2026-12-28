import { nextTick } from "vue";

/**
 * The button just used often disappears once the action is done. The keyboard focus then moves
 * to what replaces it, or to the main action, or to the screen.
 */
export async function followFocus<T>(work: () => Promise<T> | T): Promise<T> {
  const from = document.activeElement;
  const around = from?.closest("li");
  const result = await work();
  if (from instanceof HTMLElement && from !== document.body) void recover(from, around ?? null);
  return result;
}

async function recover(from: HTMLElement, around: Element | null): Promise<void> {
  await nextTick();
  // The state may arrive just after the command's answer.
  for (let i = 0; i < 10 && from.isConnected; i++) await new Promise((done) => setTimeout(done, 50));
  if (from.isConnected || document.activeElement !== document.body) return;
  const near = around?.isConnected ? around.querySelector<HTMLElement>("button:not([aria-disabled='true'])") : null;
  // Under an open game page, the list stays in the document, hidden.
  const main = [...document.querySelectorAll<HTMLElement>("main")].find((m) => m.style.display !== "none");
  (near ?? main?.querySelector<HTMLElement>(".go") ?? main)?.focus();
}

/**
 * A card is about to leave: the focus moves to the next one, or the previous one, or the screen.
 * On a game page, these are the cards of the list underneath.
 */
export async function focusAfter(id: string, work: () => Promise<boolean>): Promise<void> {
  const cards = [...document.querySelectorAll<HTMLElement>("[data-game]")].map((card) => card.dataset.game!);
  const at = cards.indexOf(id);
  const next = at < 0 ? undefined : (cards[at + 1] ?? cards[at - 1]);
  if (!(await work())) return;
  const gone = () => document.querySelector(`[data-game="${CSS.escape(id)}"]`) === null;
  const main = () => [...document.querySelectorAll<HTMLElement>("main")].find((m) => m.style.display !== "none" && !m.classList.contains("sheet"));
  // The state may arrive after the answer, and the game page takes a moment to close.
  for (let i = 0; i < 20 && !(gone() && main()); i++) await new Promise((done) => setTimeout(done, 25));
  await nextTick();
  const card = next === undefined ? null : main()?.querySelector<HTMLElement>(`[data-game="${CSS.escape(next)}"]`);
  (card?.querySelector<HTMLElement>("button:not([aria-disabled='true'])") ?? card?.querySelector<HTMLElement>("a") ?? main())?.focus();
}
