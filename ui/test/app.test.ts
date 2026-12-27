import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createApp } from "vue";
import App from "../src/App.vue";
import { fakeApi, FIXTURES, type Options } from "../src/dev/fake";
import { ROUTES } from "../src/router";
import { connect } from "../src/store";

let stop = (): void => {};
const warnings: unknown[] = [];

const settle = () => new Promise((done) => setTimeout(done, 5));
const text = () => document.body.textContent!.replace(/\s+/g, " ").trim();
const all = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)];
const button = (label: string) => {
  const found = all("button").find((b) => b.textContent!.replace(/\s+/g, " ").includes(label));
  if (!found) throw new Error(`bouton absent : ${label}`);
  return found;
};
async function press(label: string): Promise<void> {
  button(label).focus();
  button(label).click();
  await settle();
}
async function go(name: string): Promise<void> {
  location.hash = `#/${name}`;
  dispatchEvent(new Event("hashchange"));
  await settle();
}
async function open(scenario: string, options: Options = {}, route = "accueil") {
  const api = fakeApi(scenario, options);
  const app = createApp(App);
  app.config.warnHandler = (message) => warnings.push(message);
  app.config.errorHandler = (error) => warnings.push(error);
  app.mount(document.body.appendChild(document.createElement("div")));
  const disconnect = connect(api);
  stop = () => {
    disconnect();
    app.unmount();
  };
  await go(route);
  return api;
}

beforeEach(() => {
  document.body.innerHTML = "";
  warnings.length = 0;
  vi.stubGlobal("scrollTo", () => {});
});
afterEach(() => {
  stop();
  expect(warnings).toEqual([]);
});

test.each(Object.keys(FIXTURES))("%s : chaque écran s'affiche", async (scenario) => {
  for (const { name } of ROUTES) {
    await open(scenario, {}, name);
    expect(text()).not.toMatch(/undefined|null|NaN|Invalid|\[object/);
    expect(all("h1")).toHaveLength(1);
    for (const control of all("button, a, input, select"))
      expect(
        control.textContent!.trim() || control.getAttribute("aria-label") || document.querySelector(`label[for="${control.id}"]`) || control.closest("label"),
      ).toBeTruthy();
    stop();
  }
  await open(scenario);
});

test("un clic sur une notification change d'écran", async () => {
  await open("active");
  await go("comptes");
  expect(all("h1")[0]!.textContent).toBe("Comptes");
  expect(all('nav [aria-current="page"]').map((a) => a.textContent)).toEqual([expect.stringContaining("Comptes")]);
  await go("nimporte");
  expect(all("h1")[0]!.textContent).toBe("Accueil");
});

test("chargement, puis erreur au démarrage avec nouvel essai", async () => {
  await open("active", { load: "wait" });
  expect(text()).toContain("Ouverture de razzia");
  stop();
  const api = await open("active", { load: "storage" });
  expect(text()).toContain("Les données de razzia sont illisibles");
  api.getSnapshot = async () => api.snapshot();
  await press("Réessayer");
  expect(text()).toContain("Tout est à jour");
});

test("l'action la plus urgente vient d'abord, puis la suivante", async () => {
  const api = await open("action_required");
  expect(all("#todo")[0]!.textContent).toBe("Epic demande une vérification anti-robot");
  await press("Ouvrir Epic");
  expect(api.calls).toEqual(["open_offer epic:les-jardins-de-brume"]);
  expect(text()).toContain("5 jeux attendent");
  expect(all("#todo")[0]!.textContent).toBe("Gratuit sur Steam, à vous de l’ajouter");
  expect(document.activeElement?.textContent).toContain("Ouvrir Steam");
});

test("session expirée : le bouton mène à Comptes, sauf pour Steam", async () => {
  await open("active", { account: { epic: "expired" } });
  expect(text()).toContain("Epic a fermé votre session");
  stop();
  const api = await open("action_required");
  expect(text()).not.toContain("Se reconnecter");
  api.openOffer = async () => {};
  await press("Ouvrir Steam");
  expect(text()).toContain("razzia ne voit pas votre bibliothèque Steam");
});

test("compte absent : le jeu menacé passe en action, pas en « à jour »", async () => {
  const api = await open("active", { account: { gog: "disconnected" } });
  expect(text()).not.toContain("Tout est à jour");
  await press("Se connecter");
  expect(api.calls).toEqual(["login gog"]);
});

test("fenêtre refermée sans effet : c'est dit", async () => {
  const api = await open("action_required");
  api.openOffer = async () => {};
  await press("Ouvrir Epic");
  expect(all('[role="alert"]')[0]!.textContent).toContain("n’a pas vu de changement");
});

test("le clavier garde sa place quand un bouton disparaît", async () => {
  await open("active", {}, "comptes");
  await press("Se déconnecter d’Epic");
  await press("Effacer et se déconnecter");
  expect(document.activeElement?.textContent).toContain("Se connecter à Epic");
  await press("Pause");
  expect(document.activeElement?.textContent).toContain("Reprendre");
});

test("offre terminée ou abonnement : pas de fausse échéance", async () => {
  const api = await open("action_required");
  api.now = () => Date.parse("2027-01-02T10:00:00Z");
  await press("Pause");
  expect(text()).toContain("Offre terminée le 27 décembre à 22:00");
  expect(text()).not.toMatch(/[Ee]ncore terminé/);
});

test("notification seule : l'utilisateur ajoute le jeu lui-même", async () => {
  await open("active", { mode: { gog: "notify" } });
  expect(text()).toContain("Un jeu à récupérer vous-même");
  expect(text()).toContain("Gratuit sur GOG, à vous de l’ajouter");
});

test("une commande refusée s'explique, et le message se ferme", async () => {
  await open("active", { fail: "busy" });
  await press("Contrôler");
  expect(all('[role="alert"]')[0]!.textContent).toContain("Une opération est déjà en cours");
  all('[aria-label="Fermer ce message"]')[0]!.click();
  await settle();
  expect(all('[role="alert"]')).toHaveLength(0);
});

test("hors ligne : le contrôle est bloqué", async () => {
  const api = await open("offline");
  expect(button("Contrôler").getAttribute("aria-disabled")).toBe("true");
  await press("Contrôler");
  expect(api.calls).toEqual([]);
});

test("la déconnexion prévient et attend une confirmation", async () => {
  const api = await open("active", {}, "comptes");
  await press("Se déconnecter d’Epic");
  expect(all("dialog")[0]!.textContent).toContain("efface de ce PC votre session");
  await press("Annuler");
  expect(api.calls).toEqual([]);
  await press("Se déconnecter d’Epic");
  await press("Effacer et se déconnecter");
  expect(api.calls).toEqual(["logout epic"]);
  expect(text()).toContain("Non connecté");
});

test("réglages : enregistrés aussitôt, dans l'ordre", async () => {
  const api = await open("active", {}, "reglages");
  all("#autostart")[0]!.click();
  all("#acquired")[0]!.click();
  await settle();
  expect(api.calls).toHaveLength(2);
  expect(api.snapshot().settings).toMatchObject({ autostart: false, notify_acquired: false, notify_action: true });
  expect(text()).toContain("Enregistré");
});

test("réglage refusé : l'ancienne valeur revient", async () => {
  await open("active", { fail: "invalid_settings" }, "reglages");
  const box = all("#autostart")[0] as HTMLInputElement;
  box.click();
  await settle();
  expect(box.checked).toBe(true);
  expect(text()).toContain("Vos réglages précédents sont conservés");
});

test("À propos : lien actif vers GamerPower", async () => {
  await open("active", {}, "reglages");
  expect(all('a[href="https://www.gamerpower.com/"]')).toHaveLength(1);
});

test("premier lancement : une boutique à la fois, rien ne s'ouvre sans clic", async () => {
  const api = await open("onboarding");
  expect(all("nav")).toHaveLength(0);
  await press("Commencer");
  expect(text()).toContain("vraie boutique Epic va s’ouvrir. razzia ne voit jamais votre mot de passe");
  expect(text()).toContain("renonciation au droit de rétractation");
  await press("Plus tard");
  expect(text()).toContain("vous en désabonne aussitôt");
  await press("Plus tard");
  expect(text()).toContain("vous l’ajoutez vous-même");
  expect(text()).not.toContain("Se connecter");
  await press("Continuer");
  expect(text()).toContain("Plus tard, depuis l’écran Comptes");
  expect(api.calls).toEqual([]);
  await press("Ouvrir razzia");
  expect(api.snapshot().settings).toMatchObject({ onboarding_done: true, modes: { epic: "auto", gog: "auto", steam: "notify" } });
  expect(text()).toContain("Aucune boutique n’est connectée");
});

test("premier lancement : connexion, puis récapitulatif", async () => {
  const api = await open("onboarding");
  await press("Commencer");
  await press("Se connecter");
  expect(api.calls).toEqual(["login epic"]);
  expect(text()).toContain("Epic est connecté");
  await press("Continuer");
  await press("Retour");
  expect(text()).toContain("Epic est connecté");
});

test("premier lancement : « Plus tard » reste possible fenêtre ouverte", async () => {
  await open("onboarding", { account: { epic: "busy" } });
  await press("Commencer");
  expect(text()).toContain("Fenêtre ouverte");
  await press("Plus tard");
  expect(text()).toContain("Connecter GOG");
});

test("Steam : ni connexion ni mode automatique, nulle part", async () => {
  const api = await open("active", { mode: { steam: "auto" }, account: { steam: "expired" } }, "comptes");
  expect(all(".accounts li")[2]!.querySelectorAll("button")).toHaveLength(0);
  expect(text()).not.toContain("Steam à reconnecter");
  await go("reglages");
  expect(all('input[name="mode-steam"]').map((i) => (i as HTMLInputElement).value)).toEqual(["notify", "off"]);
  expect((all('input[name="mode-steam"]')[0] as HTMLInputElement).checked).toBe(true);
  all("#autostart")[0]!.click();
  await settle();
  expect(api.snapshot().settings.modes.steam).toBe("notify");
});

test("simulation : annoncée partout", async () => {
  for (const scenario of ["active", "onboarding"]) {
    await open(scenario, { dry: true });
    expect(text()).toContain("n’ajoute aucun jeu");
    stop();
  }
  await open("active");
  expect(text()).not.toContain("n’ajoute aucun jeu");
});

test("historique : vide, en erreur, puis relu après un ajout", async () => {
  await open("empty", {}, "historique");
  expect(text()).toContain("Aucun jeu récupéré");
  stop();
  await open("active", { history: "storage" }, "historique");
  expect(text()).toContain("L’historique ne s’affiche pas");
  stop();
  const api = await open("failures");
  const reload = vi.spyOn(api, "getHistory");
  await press("Ouvrir Epic");
  expect(reload).toHaveBeenCalled();
});

test("jaquette en erreur : le dessin la remplace", async () => {
  await open("active", { covers: "broken" });
  const before = all(".shelf img").length;
  expect(before).toBeGreaterThan(0);
  for (const image of all(".shelf img")) image.dispatchEvent(new Event("error"));
  await settle();
  expect(all(".shelf img")).toHaveLength(0);
  expect(all(".shelf .cover svg")).toHaveLength(before);
});

test("ni v-html, ni style écrit dans un gabarit", () => {
  const sources = import.meta.glob<string>("../src/**/*.vue", { eager: true, query: "?raw", import: "default" });
  expect(Object.keys(sources).length).toBeGreaterThan(10);
  for (const source of Object.values(sources)) expect(source).not.toMatch(/v-html|innerHTML|[\s"]style="/);
});
