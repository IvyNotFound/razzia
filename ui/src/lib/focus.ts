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
