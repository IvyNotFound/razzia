import { nextTick } from "vue";

/**
 * Le bouton utilisé disparaît souvent une fois l'action faite. Le clavier reprend alors
 * sur ce qui le remplace, sinon sur l'action principale, sinon sur l'écran.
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
  // L'état peut arriver juste après la réponse de la commande.
  for (let i = 0; i < 10 && from.isConnected; i++) await new Promise((done) => setTimeout(done, 50));
  if (from.isConnected || document.activeElement !== document.body) return;
  const near = around?.isConnected ? around.querySelector<HTMLElement>("button:not([aria-disabled='true'])") : null;
  // Sous une fiche ouverte, la liste reste dans la page, masquée.
  const main = [...document.querySelectorAll<HTMLElement>("main")].find((m) => m.style.display !== "none");
  (near ?? main?.querySelector<HTMLElement>(".go") ?? main)?.focus();
}

/**
 * Une carte va partir : le clavier passe à la suivante, sinon à la précédente, sinon à l'écran.
 * Sur une fiche, ce sont les cartes de la liste restée dessous.
 */
export async function focusAfter(id: string, work: () => Promise<boolean>): Promise<void> {
  const cards = [...document.querySelectorAll<HTMLElement>("[data-game]")].map((card) => card.dataset.game!);
  const at = cards.indexOf(id);
  const next = at < 0 ? undefined : (cards[at + 1] ?? cards[at - 1]);
  if (!(await work())) return;
  const gone = () => document.querySelector(`[data-game="${CSS.escape(id)}"]`) === null;
  const main = () => [...document.querySelectorAll<HTMLElement>("main")].find((m) => m.style.display !== "none" && !m.classList.contains("sheet"));
  // L'état peut arriver après la réponse, et la fiche met un instant à se fermer.
  for (let i = 0; i < 20 && !(gone() && main()); i++) await new Promise((done) => setTimeout(done, 25));
  await nextTick();
  const card = next === undefined ? null : main()?.querySelector<HTMLElement>(`[data-game="${CSS.escape(next)}"]`);
  (card?.querySelector<HTMLElement>("button:not([aria-disabled='true'])") ?? card?.querySelector<HTMLElement>("a") ?? main())?.focus();
}
