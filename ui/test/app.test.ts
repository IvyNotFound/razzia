import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createApp } from "vue";
import App from "../src/App.vue";
import { fakeApi, FIXTURES, type Options } from "../src/dev/fake";
import { clearFilter, filters } from "../src/lib/filter";
import { ROUTES } from "../src/router";
import { setLanguage } from "../src/i18n";
import { app, connect } from "../src/store";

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
  const api = fakeApi(scenario, { language: "fr", ...options });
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

beforeEach(async () => {
  await setLanguage("fr");
  document.body.innerHTML = "";
  warnings.length = 0;
  localStorage.clear();
  clearFilter(filters.accueil);
  clearFilter(filters.historique);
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
  expect(text()).toContain("Ouverture de Razzia");
  stop();
  const api = await open("active", { load: "storage" });
  expect(text()).toContain("Les données de Razzia sont illisibles");
  api.getSnapshot = async () => api.snapshot();
  await press("Réessayer");
  expect(text()).toContain("Tout est à jour");
});

test("l'action la plus urgente vient d'abord, puis la suivante", async () => {
  const api = await open("action_required");
  expect(all("#todo")[0]!.textContent).toBe("Epic demande une vérification anti-robot");
  await press("Ouvrir Epic");
  expect(api.calls).toEqual(["open_offer epic:les-jardins-de-brume"]);
  expect(text()).toContain("6 jeux attendent");
  expect(all("#todo")[0]!.textContent).toBe("À récupérer dans Steam");
  expect(document.activeElement?.textContent).toContain("Ouvrir dans Steam");
});

test("session expirée : le bouton mène à Comptes, sauf pour Steam", async () => {
  await open("active", { account: { epic: "expired" } });
  expect(text()).toContain("Epic a fermé votre session");
  stop();
  const api = await open("action_required", { web: true });
  expect(text()).not.toContain("Se reconnecter");
  api.openOffer = async () => {};
  await press("Ouvrir Steam");
  expect(text()).toContain("Razzia ne voit pas votre bibliothèque Steam");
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
  await press("Se déconnecter : Epic");
  await press("Effacer et se déconnecter");
  expect(document.activeElement?.textContent).toContain("Se connecter : Epic");
  await press("Pause");
  expect(document.activeElement?.textContent).toContain("Reprendre");
});

test("offre terminée ou abonnement : pas de fausse échéance", async () => {
  const api = await open("action_required");
  api.now = () => Date.parse("2027-01-02T10:00:00Z");
  await press("Pause");
  expect(text()).toContain("Offre terminée : 27 déc., 22:00");
  expect(text()).not.toMatch(/[Ee]ncore terminé/);
});

test("« Je l'ai ajouté » : seulement là où Razzia ne voit pas le jeu", async () => {
  const shown = () => all("button").filter((b) => b.textContent!.includes("Je l’ai ajouté")).length;
  await open("action_required");
  expect(shown()).toBe(2); // les deux de Steam ; ni Epic ni GOG, connectés en automatique
  stop();
  await open("active");
  expect(shown()).toBe(0);
  stop();
  await open("active", { account: { gog: "disconnected" } });
  expect(shown()).toBe(1);
  stop();
  const api = await open("active", { mode: { gog: "notify" } });
  const saved = all("nav a")[1]!.textContent;
  await press("Je l’ai ajouté");
  expect(api.calls).toEqual(["mark_owned gog:memento-quest"]);
  expect(text()).toContain("Tout est à jour");
  expect(text()).toContain("Memento Quest");
  expect(all("nav a")[1]!.textContent).toBe(saved);
  stop();
  await open("active", { mode: { gog: "notify" }, fail: "busy" });
  await press("Je l’ai ajouté");
  expect(text()).toContain("Réessayez dans un instant");
  expect(shown()).toBe(1);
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
  await press("Se déconnecter : Epic");
  expect(all("dialog")[0]!.textContent).toContain("efface de ce PC votre session");
  await press("Annuler");
  expect(api.calls).toEqual([]);
  await press("Se déconnecter : Epic");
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

test("tutoriel : sept étapes, rien ne s'ouvre sans clic", async () => {
  const api = await open("onboarding");
  const steps: [string, string, string][] = [
    ["1 sur 7", "moi c’est Razzia", "Commencer"],
    ["2 sur 7", "aucun moyen de paiement", "Continuer"],
    ["3 sur 7", "vous désabonne aussitôt", "Plus tard"],
    ["4 sur 7", "droit de rétractation", "Plus tard"],
    ["5 sur 7", "Vous l’ajoutez vous-même", "Continuer"],
    ["6 sur 7", "petite flèche", "Continuer"],
  ];
  for (const [count, words, next] of steps) {
    expect(text()).toContain(count);
    expect(text()).toContain(words);
    expect(text()).toContain("Passer le tutoriel");
    expect(all("h1")).toHaveLength(1);
    await press(next);
  }
  expect(text()).toContain("Pas encore connecté");
  expect(api.calls).toEqual([]);
  await press("Lancer la première recherche");
  expect(api.calls.map((call) => call.split(" ")[0])).toEqual(["save_settings", "check_now"]);
  expect(api.snapshot().settings).toMatchObject({ onboarding_done: true, modes: { epic: "auto", gog: "auto", steam: "notify" } });
  expect(all("nav")).toHaveLength(1);
});

test("tutoriel : « Passer » mène à l'accueil sans rien ouvrir", async () => {
  const api = await open("onboarding");
  await press("Passer le tutoriel");
  expect(api.snapshot().settings.onboarding_done).toBe(true);
  expect(api.calls).toHaveLength(1);
  expect(text()).toContain("Aucune boutique n’est connectée");
});

test("tutoriel : fermé en route, il reprend au même endroit avec ses connexions", async () => {
  const api = await open("onboarding");
  await press("Commencer");
  await press("Continuer");
  await press("Se connecter");
  expect(api.calls).toEqual(["login gog"]);
  expect(text()).toContain("GOG est connecté");
  await press("Continuer");
  stop();
  await open("onboarding", { account: { gog: "connected" } });
  expect(text()).toContain("4 sur 7");
  await press("Retour");
  expect(text()).toContain("GOG est connecté");
});

test("tutoriel : connexion annulée, en échec, en cours", async () => {
  for (const [fail, words] of [["closed_by_user", "Connexion annulée"], ["store_changed", "La page de la boutique a changé"]] as const) {
    localStorage.setItem("razzia.tutoriel", "2");
    await open("onboarding", { fail });
    await press("Se connecter");
    expect(text()).toContain(words);
    expect(text()).toContain("Réessayer");
    await press("Plus tard");
    expect(text()).not.toContain(words);
    stop();
  }
  localStorage.setItem("razzia.tutoriel", "3");
  await open("onboarding", { account: { epic: "busy" } });
  expect(text()).toContain("Terminez dans la fenêtre d’Epic");
  await press("Plus tard");
  expect(text()).toContain("5 sur 7");
});

test("tutoriel : les choix de démarrage sont enregistrés aussitôt", async () => {
  localStorage.setItem("razzia.tutoriel", "5");
  const api = await open("onboarding");
  all("#t-autostart")[0]!.click();
  await settle();
  expect(api.snapshot().settings).toMatchObject({ autostart: false, onboarding_done: false });
});

test("Epic : ce que Razzia déclare est dit à côté du choix du mode", async () => {
  const said = "plus de 18 ans, accepte le contrat de licence d’Epic et la renonciation au droit de rétractation";
  const notify = () => all('input[name="mode-epic"][value="notify"]')[0]!;
  localStorage.setItem("razzia.tutoriel", "3");
  const tour = await open("onboarding");
  expect(text()).toContain(said);
  notify().click();
  await settle();
  expect(tour.snapshot().settings).toMatchObject({ onboarding_done: false, modes: { epic: "notify", gog: "auto" } });
  stop();
  const api = await open("active", {}, "reglages");
  expect(text()).toContain(said);
  notify().click();
  await settle();
  expect(api.snapshot().settings.modes.epic).toBe("notify");
});

const DECLARES = "vous avez plus de 18 ans";

test("Comptes : la déclaration d'Epic précède la connexion, tant qu'il n'est pas connecté", async () => {
  for (const state of ["disconnected", "expired", "unknown", "busy"] as const) {
    await open("active", { account: { epic: state === "busy" ? "disconnected" : state } }, "comptes");
    const consent = all("#epic-consent")[0]!;
    expect(consent.textContent!.replace(/\s/g, " ")).toContain(DECLARES);
    expect(consent.compareDocumentPosition(button(": Epic")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    stop();
  }
  const api = await open("active", { account: { epic: "disconnected" } }, "comptes");
  all('input[name="mode-epic"][value="notify"]')[0]!.click();
  await settle();
  expect(api.snapshot().settings.modes.epic).toBe("notify");
  await press("Se connecter : Epic");
  expect(api.calls.at(-1)).toBe("login epic");
  expect(text()).not.toContain(DECLARES);
});

test("accueil : aucune connexion à Epic sans avoir vu la déclaration", async () => {
  // Jamais connecté : toujours par Comptes.
  let api = await open("active", { waiting: "epic", account: { epic: "disconnected" } });
  await press("Se connecter");
  expect(api.calls).toEqual([]);
  expect(location.hash).toBe("#/comptes");
  await go("accueil");
  stop();

  // Session expirée : par Comptes la première fois, directement ensuite.
  localStorage.clear();
  api = await open("active", { waiting: "epic", account: { epic: "expired" } });
  await press("Se connecter");
  expect(api.calls).toEqual([]);
  dispatchEvent(new Event("hashchange"));
  await settle();
  expect(text()).toContain(DECLARES);
  await go("accueil");
  await press("Se connecter");
  expect(api.calls).toEqual(["login epic"]);
  await go("accueil");
  stop();

  // La page d'une offre permet aussi de se connecter.
  localStorage.clear();
  api = await open("action_required", { account: { epic: "expired" } });
  await press("Ouvrir Epic");
  expect(api.calls).toEqual([]);
  expect(location.hash).toBe("#/comptes");
});

test("tutoriel : revu depuis Réglages, il ne change rien", async () => {
  const api = await open("active", {}, "reglages");
  await press("Revoir le tutoriel");
  expect(text()).toContain("1 sur 7");
  await press("Fermer le tutoriel");
  expect(all("nav")).toHaveLength(1);
  expect(api.calls).toEqual([]);
});

test("Steam prévient seulement : pas de session à surveiller, mais un bouton pour se connecter", async () => {
  await open("active", { account: { steam: "expired" } }, "comptes");
  const row = all('[data-store="steam"]')[0]!;
  expect([...row.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Se connecter : Steam"]);
  expect(row.textContent).toContain("Connectez-vous si vous préférez l’ajout automatique");
  expect(text()).not.toContain("Steam à reconnecter");
});

test("Comptes, Steam : l'accord active et connecte ; rien avant, retour en arrière sinon", async () => {
  const note = () => all("nav a")[2]!.textContent;
  for (const mode of ["notify", "off"] as const) {
    const api = await open("active", { mode: { steam: mode }, account: { steam: "disconnected" } }, "comptes");
    expect(note()).toContain("2 connectés");
    await press("Se connecter : Steam");
    expect(text()).toContain("Votre compte pourrait être restreint");
    expect(api.calls).toEqual([]);
    expect(document.activeElement?.textContent).toBe("Annuler");
    await press("Annuler");
    expect(document.activeElement?.textContent).toContain("Se connecter : Steam");
    expect(api.calls).toEqual([]);

    await press("Se connecter : Steam");
    const login = api.login;
    api.login = async () => {
      throw "closed_by_user";
    };
    await press("Activer et se connecter");
    await settle();
    expect(api.snapshot().settings.modes.steam).toBe("notify");
    expect(text()).toContain("Steam n’est pas connecté : il reste en « Notification seule ».");
    expect(all('[role="alert"]')).toHaveLength(0);

    api.login = login;
    await press("Se connecter : Steam");
    await press("Activer et se connecter");
    await settle();
    expect(api.snapshot().settings.modes.steam).toBe("auto");
    expect(note()).toContain("3 connectés");

    await press("Se déconnecter : Steam");
    expect(all("dialog")[0]!.textContent!.replace(/\s/g, " ")).toContain("Steam repassera en « Notification seule ».");
    await press("Effacer et se déconnecter");
    await settle();
    expect(api.snapshot().settings.modes.steam).toBe("notify");
    expect(note()).toContain("2 connectés");
    stop();
  }
});

test("Comptes, Steam : un échec garde son explication après le retour en arrière", async () => {
  const api = await open("active", { account: { steam: "disconnected" } }, "comptes");
  api.login = async () => {
    throw "login_refused";
  };
  await press("Se connecter : Steam");
  await press("Activer et se connecter");
  await settle();
  expect(api.snapshot().settings.modes.steam).toBe("notify");
  expect(all('[role="alert"]')[0]!.textContent).toContain("La connexion a été refusée");
});

test("Steam automatique : l'avertissement d'abord, rien d'enregistré sans accord", async () => {
  const api = await open("active", { account: { steam: "disconnected" } }, "reglages");
  const auto = () => all('input[name="mode-steam"][value="auto"]')[0] as HTMLInputElement;
  auto().click();
  await settle();
  expect(text()).toContain("Votre compte pourrait être restreint");
  expect(api.calls).toEqual([]);
  await press("Annuler");
  expect((all('input[name="mode-steam"][value="notify"]')[0] as HTMLInputElement).checked).toBe(true);
  expect(document.activeElement?.getAttribute("name")).toBe("mode-steam");
  auto().click();
  await settle();
  await press("Activer malgré tout");
  expect(api.snapshot().settings.modes.steam).toBe("auto");
  expect(text()).toContain("Razzia les ajoute aussi");
  // Accepté : le rappel reste écrit, et Steam se connecte comme les autres.
  expect(text()).toContain("Votre compte pourrait être restreint");
  await go("comptes");
  await press("Se connecter : Steam");
  expect(api.calls.at(-1)).toBe("login steam");
});

test("tutoriel, Steam automatique : connexion réussie, abandonnée, ou remise à plus tard", async () => {
  const start = async (options: Options = {}) => {
    localStorage.setItem("razzia.tutoriel", "4");
    const api = await open("onboarding", options);
    all('input[name="mode-steam"][value="auto"]')[0]!.click();
    await settle();
    expect(api.calls).toEqual([]);
    await press("Activer malgré tout");
    expect(text()).toContain("Connectez Steam");
    return api;
  };
  let api = await start();
  await press("Se connecter");
  expect(text()).toContain("Steam est connecté");
  await press("Continuer");
  expect(api.snapshot().settings.modes.steam).toBe("auto");
  stop();
  api = await start({ fail: undefined });
  api.login = async () => {
    throw "closed_by_user";
  };
  await press("Se connecter");
  await settle();
  expect(api.snapshot().settings.modes.steam).toBe("notify");
  expect(text()).toContain("Steam n’est pas connecté : il reste en « Notification seule ».");
  stop();
  api = await start();
  await press("Plus tard");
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
  expect(text()).toContain("Rien de récupéré");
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
  expect(all(".shelf .cover > svg")).toHaveLength(before);
});

test("le raton : un par écran, et il rit si on le chatouille", async () => {
  await open("active");
  expect(all("img.mascot")).toHaveLength(1);
  for (let i = 0; i < 5; i++) {
    expect(all("img.mascot")[0]!.className).toContain("dort");
    all("img.mascot")[0]!.click();
    await settle();
  }
  expect(all("img.mascot")[0]!.className).toContain("rigole");
  expect(all("img.mascot")[0]!.getAttribute("alt")).toBe("");
  stop();
  for (const [scenario, options, route, pose] of [
    ["action_required", {}, "accueil", "presse"],
    ["active", { mode: { gog: "notify" } }, "accueil", "a_toi"],
    ["failures", {}, "accueil", "desole"],
    ["checking", {}, "accueil", "patiente"],
    ["claiming", {}, "accueil", "ajout"],
    ["paused", {}, "accueil", "pause"],
    ["offline", {}, "accueil", "debranche"],
    ["empty", {}, "accueil", "perdu"],
    ["active", {}, "historique", "collection"],
    ["empty", {}, "historique", "perdu"],
    ["active", {}, "reglages", "reflechit"],
  ] as const) {
    await open(scenario, options, route);
    expect(all("img.mascot").map((i) => i.className.split(" ").find((c) => !["mascot", "pose", "big"].includes(c)))).toEqual([pose]);
    stop();
  }
  await open("active");
});

test("ni v-html, ni style écrit dans un gabarit", () => {
  const sources = import.meta.glob<string>("../src/**/*.vue", { eager: true, query: "?raw", import: "default" });
  expect(Object.keys(sources).length).toBeGreaterThan(10);
  for (const source of Object.values(sources)) expect(source).not.toMatch(/v-html|innerHTML|[\s"]style="/);
});

test("langue : choisie dans Réglages, appliquée aussitôt et enregistrée", async () => {
  const api = await open("active", {}, "reglages");
  const select = all("#language")[0] as HTMLSelectElement;
  select.value = "ar";
  select.dispatchEvent(new Event("change"));
  await vi.waitFor(() => expect(document.documentElement.dir).toBe("rtl"));
  expect(document.documentElement.lang).toBe("ar");
  expect(api.snapshot().settings.language).toBe("ar");
  await settle();
  expect(text()).not.toContain("Réglages");
  select.value = "";
  select.dispatchEvent(new Event("change"));
  await vi.waitFor(() => expect(document.documentElement.lang).toBe("en"));
  expect(document.documentElement.dir).toBe("ltr");
  expect(api.snapshot().settings.language).toBeNull();
});

test("langue : proposée dès le premier écran du tutoriel", async () => {
  const api = await open("onboarding");
  const select = all("#language")[0] as HTMLSelectElement;
  select.value = "ja";
  select.dispatchEvent(new Event("change"));
  await vi.waitFor(() => expect(document.documentElement.lang).toBe("ja"));
  expect(api.snapshot().settings).toMatchObject({ language: "ja", onboarding_done: false });
});

test("barre de titre : trois boutons nommés, sans erreur hors de Tauri", async () => {
  await open("active");
  const buttons = all(".bar button");
  expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual(["Réduire", "Agrandir", "Fermer"]);
  for (const b of buttons) b.click();
  expect(all("[data-tauri-drag-region]")).toHaveLength(1);
  dispatchEvent(new Event("blur"));
  await settle();
  expect(all(".bar")[0]!.className).toContain("asleep");
});

test("décor : un lieu par écran, et l'état de Razzia passe avant la pose du lieu", async () => {
  const seen = async (state: string, options: Options = {}) => {
    const found: string[] = [];
    await open(state, options);
    for (const { name } of ROUTES) {
      await go(name);
      await new Promise((done) => setTimeout(done, 5));
      const place = all(".side .place").at(-1);
      found.push(`${place?.classList[1]} ${place?.querySelector(".mascot")?.classList[1]}`);
    }
    stop();
    return found;
  };
  expect(await seen("active")).toEqual(["ile dort", "terrier collection", "cabane connecte", "atelier reflechit"]);
  expect(await seen("paused")).toEqual(["ile pause", "terrier pause", "cabane pause", "atelier pause"]);
});

test("fiche : la carte l'ouvre, Échap et le bouton ramènent à la liste", async () => {
  const back = vi.spyOn(history, "back").mockImplementation(() => void (location.hash = "#/accueil"));
  const api = await open("active");
  const link = all('[data-game="gog:memento-quest"] a')[0] as HTMLAnchorElement;
  expect(link.getAttribute("href")).toBe("#/jeu/gog%3Amemento-quest");
  // Un jeu mystère n'a rien à montrer.
  expect(all(".upcoming a")).toHaveLength(0);
  for (const leave of [() => press("Retour"), async () => void dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))]) {
    location.hash = "#/jeu/gog%3Amemento-quest";
    dispatchEvent(new Event("hashchange"));
    await settle();
    await settle();
    expect(all(".sheet h1")[0]!.textContent).toBe("Memento Quest");
    expect(text()).toContain("La brume est retombée");
    expect(text()).toContain("14 mars 2024");
    await leave();
    dispatchEvent(new Event("hashchange"));
    await settle();
    expect(all(".sheet")).toHaveLength(0);
    expect(document.activeElement).toBe(link);
  }
  expect(back).toHaveBeenCalledTimes(2);
  back.mockRestore();
  expect(api.calls).toEqual([]);
});

test("fiche : ce que Razzia sait s'affiche avant la réponse, puis chaque manque se dit", async () => {
  const cases: [Options, string][] = [
    [{ sheet: "wait" }, "Chargement de la fiche"],
    [{ sheet: "empty" }, "La boutique n’en dit pas plus"],
    [{ sheet: "partial" }, "Atelier Sureau"],
    [{ sheet: "offline" }, "Pas de connexion à internet"],
    [{ sheet: "internal" }, "Les informations de la boutique ne s’affichent pas"],
  ];
  for (const [options, words] of cases) {
    await open("active", options);
    await go("jeu/gog%3Amemento-quest");
    await settle();
    expect(text()).toContain("encore 1 j 17 h GOG");
    expect(text()).toContain(words);
    expect(button("Ouvrir sur GOG")).toBeTruthy();
    await go("accueil");
    stop();
  }
  await open("active");
  await go("jeu/epic%3Arien");
  expect(text()).toContain("Cette offre n’existe plus");
  await go("accueil");
});

test("fiche : le texte de la boutique n'est jamais du HTML, et sa langue est annoncée", async () => {
  await open("active", { sheet: "foreign" });
  await go("jeu/gog%3Amemento-quest");
  await settle();
  expect(all(".story b")).toHaveLength(0);
  expect(text()).toContain("<b>Every plant has a mind of its own.</b>");
  expect(all(".story")[0]!.lang).toBe("en");
  expect(text()).toContain("Langue de la description : anglais");
  await go("accueil");
});

test("fiche : une seule action, celle de l'état, et une capture qui s'agrandit", async () => {
  const api = await open("action_required");
  await go("jeu/epic%3Ales-jardins-de-brume");
  await settle();
  expect(all(".sheet .go").map((b) => b.textContent!.trim())).toEqual(["Ouvrir Epic"]);
  expect(all(".sheet header")[0]!.textContent).not.toContain("Récupéré");
  all(".shots button")[1]!.click();
  await settle();
  expect(all("dialog")[0]!.textContent).toContain("2 sur 6");
  all('[aria-label="Capture suivante"]')[0]!.click();
  await settle();
  expect(all("dialog")[0]!.textContent).toContain("3 sur 6");
  await press("Fermer");
  await press("Ouvrir Epic");
  expect(api.calls).toEqual(["open_offer epic:les-jardins-de-brume"]);
  await go("accueil");
});

test("fiche : captures avant le texte, et rien de réservé quand il n'y en a pas", async () => {
  await open("active", { sheet: "long" });
  await go("jeu/gog%3Amemento-quest");
  await settle();
  expect(all(".split-view")).toHaveLength(1);
  expect(all(".shots")[0]!.compareDocumentPosition(all(".story")[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(all(".story h3").map((h) => h.textContent)).toContain("CARACTÉRISTIQUES");
  expect(all(".story li")[0]!.textContent).toMatch(/^Des énigmes/);
  await go("accueil");
  stop();
  await open("active", { sheet: "no_shots", trailer: null });
  await go("jeu/gog%3Amemento-quest");
  await settle();
  expect(all(".split-view, .shots")).toHaveLength(0);
  expect(text()).toContain("Atelier Sureau");
  await go("accueil");
});

test("filtres : absents tant que la liste est courte ou uniforme", async () => {
  await open("active", {}, "historique");
  expect(all(".filters")).toHaveLength(0);
  await go("accueil");
  expect(all(".filters")).toHaveLength(0);
});

test("filtres de l'historique : boutique et genre, total ajusté, choix gardés au retour", async () => {
  await open("active", { games: 12 }, "historique");
  const cards = () => all(".grid li").length;
  expect(cards()).toBe(15);
  expect(all(".filters .chip").map((b) => b.textContent!.trim())).toEqual(["Epic", "GOG", "Steam", "Genres"]);
  const before = all("h1")[0]!.textContent;
  await press("Steam");
  expect(button("Steam").getAttribute("aria-pressed")).toBe("true");
  expect(cards()).toBe(4);
  expect(all("h1")[0]!.textContent).not.toBe(before);
  expect(text()).toContain("Avec ces filtres : 4 sur 15");
  await press("Genres");
  expect(all("#genres label").length).toBeGreaterThan(1);
  all("#genres input")[0]!.click();
  await settle();
  expect(button("Genres").textContent).toContain("1");
  button("Genres").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  await settle();
  expect(all("#genres")).toHaveLength(0);
  await go("comptes");
  await go("historique");
  expect(text()).toContain("Avec ces filtres");
  await press("Tout afficher");
  expect(cards()).toBe(15);
  expect(document.activeElement?.closest(".filters")).toBeTruthy();
});

test("filtre sans résultat : c'est dit, avec un seul raton", async () => {
  await open("active", { games: 12 }, "historique");
  filters.historique.genres.push("fighting");
  await settle();
  expect(text()).toContain("Rien avec ces filtres");
  expect(all("img.mascot").map((m) => m.className)).toEqual([expect.stringContaining("perdu")]);
  await press("Tout afficher");
  expect(text()).not.toContain("Rien avec ces filtres");
});

test("filtre de l'accueil : jamais un jeu à traiter ni un échec n'est caché", async () => {
  await open("failures");
  filters.accueil.stores.push("gog");
  await settle();
  expect(all(".failed li")).toHaveLength(5);
  stop();
  await open("action_required");
  expect(all(".focus, .rows li").length).toBe(7);
  stop();
  await open("crowded");
  expect(new Set(all(".shelf li").map((li) => li.dataset.game!.split(":")[0]))).toEqual(new Set(["gog"]));
});

test("filtres : sans genre connu, seules les boutiques se choisissent", async () => {
  await open("crowded", { genres: false });
  expect(all(".filters .chip")).toHaveLength(3);
});

test("Steam dans son logiciel : pas de fausse alerte, un rappel de « Je l'ai ajouté »", async () => {
  const api = await open("action_required");
  await press("Ouvrir dans Steam");
  expect(api.calls).toEqual(["open_offer steam:turbo-taupe"]);
  expect(all('[role="alert"]')).toHaveLength(0);
  expect(text()).toContain("C’est fait dans Steam ? Cliquez sur « Je l’ai ajouté ».");
  await press("Je l’ai ajouté");
  expect(text()).not.toContain("C’est fait dans Steam");
  expect(text()).not.toContain("À récupérer dans Steam");
});

test("fiche : le bouton dit où le jeu s'ouvrira vraiment", async () => {
  const label = async (scenario: string, id: string, options: Options = {}) => {
    await open(scenario, options);
    await go(`jeu/${encodeURIComponent(id)}`);
    await settle();
    const found = all(".sheet .buttons button")[0]!.textContent!.trim();
    await go("accueil");
    stop();
    return found;
  };
  expect(await label("active", "epic:les-jardins-de-brume")).toBe("Ouvrir dans Epic");
  expect(await label("active", "epic:les-jardins-de-brume", { web: true })).toBe("Ouvrir sur Epic");
  expect(await label("active", "epic:les-jardins-de-brume", { clients: [] })).toBe("Ouvrir sur Epic");
  // Un jeu que Razzia doit encore ajouter ou finir reste dans sa fenêtre.
  expect(await label("active", "gog:memento-quest", { clients: ["gog"] })).toBe("Ouvrir sur GOG");
  expect(await label("action_required", "epic:les-jardins-de-brume")).toBe("Ouvrir Epic");
});

test("DLC : option, mention, jeu de base et filtre", async () => {
  const api = await open("active", { dlc: true });
  expect(all(".shelf li").map((li) => li.textContent).filter((words) => words!.includes("DLC de Turbo Taupe"))).toHaveLength(1);
  await go("reglages");
  all("#dlc")[0]!.click();
  await settle();
  expect(api.snapshot().settings.include_dlc).toBe(true);
  // Steam désactivé : la case reste visible, grisée, et garde son choix.
  all('input[name="mode-steam"][value="off"]')[0]!.click();
  await settle();
  expect((all("#dlc")[0] as HTMLInputElement).disabled).toBe(true);
  expect(api.snapshot().settings.include_dlc).toBe(true);
  const where = all("#open-in")[0] as HTMLSelectElement;
  where.value = "web";
  where.dispatchEvent(new Event("change"));
  await settle();
  expect(api.snapshot().settings.open_in).toBe("web");
  stop();
  await open("crowded", { dlc: true });
  await press("DLC");
  expect(new Set(all(".shelf li").map((li) => li.dataset.game!.split(":")[0]))).toEqual(new Set(["steam"]));
});

test("tutoriel : l'option DLC est à l'étape Steam, décochée", async () => {
  localStorage.setItem("razzia.tutoriel", "4");
  const api = await open("onboarding");
  const box = all("#dlc")[0] as HTMLInputElement;
  expect(box.checked).toBe(false);
  box.click();
  await settle();
  expect(api.snapshot().settings).toMatchObject({ include_dlc: true, onboarding_done: false });
});

test("historique : relu quand un état identique annonce des genres", async () => {
  const api = await open("active", {}, "historique");
  const read = vi.spyOn(api, "getHistory");
  await api.saveSettings(structuredClone(api.snapshot().settings));
  expect(read).toHaveBeenCalledTimes(1);
});

test("fiche : Epic ne s'ouvre jamais sans la déclaration, quel que soit l'état du jeu", async () => {
  for (const [scenario, id] of [["failures", "epic:cap-sur-orion"], ["active", "epic:les-jardins-de-brume"]] as const) {
    localStorage.clear();
    const api = await open(scenario, { web: true, account: { epic: "disconnected" } });
    await go(`jeu/${encodeURIComponent(id)}`);
    await settle();
    all(".sheet .buttons button")[0]!.click();
    await settle();
    expect(api.calls).toEqual([]);
    expect(location.hash).toBe("#/comptes");
    dispatchEvent(new Event("hashchange"));
    await settle();
    await go("accueil");
    stop();
  }
});

test("« Tout est à jour » nomme la boutique automatique qui n'est pas connectée", async () => {
  await open("active", { account: { epic: "disconnected" } });
  expect(all(".side .status")[0]!.textContent).toContain("Epic n’est pas connecté");
  stop();
  await open("active", { account: { epic: "disconnected" }, mode: { epic: "notify" } });
  expect(all(".side .status")[0]!.textContent).not.toContain("Epic n’est pas connecté");
});

test("fiche : « Réessayer » garde le clavier dans la fiche, historique en erreur compris", async () => {
  const api = await open("active", { sheet: "internal" });
  await go("jeu/gog%3Amemento-quest");
  await settle();
  api.getDetails = async (id) => ({ id, title: "", description: "Voilà.", language: "fr", developer: null, publisher: null, genres: [], genre_codes: [], released: null, screenshots: [], trailer: null });
  await press("Réessayer");
  await vi.waitFor(() => expect(document.activeElement?.closest(".sheet")).toBeTruthy());
  await go("accueil");
  stop();
  await open("active", { history: "storage" });
  await go("jeu/epic%3Arien");
  expect(text()).toContain("Les données de Razzia sont illisibles");
  expect(all(".sheet button").map((b) => b.textContent!.trim())).toContain("Réessayer");
  await go("accueil");
});

test("« Je l'ai ajouté » entre dans l'historique, et s'annule tant que l'offre est là", async () => {
  const api = await open("action_required");
  await press("Je l’ai ajouté");
  await settle();
  expect(api.snapshot().current.find((o) => o.id === "steam:turbo-taupe")).toMatchObject({ state: "already_owned", declared: true });
  await go("historique");
  expect(all(".grid li").map((li) => li.dataset.game)).toContain("steam:turbo-taupe");
  await go("accueil");
  await press("Annuler");
  await settle();
  expect(api.calls.at(-1)).toBe("unmark_owned steam:turbo-taupe");
  expect(text()).toContain("Je l’ai ajouté");
  await go("historique");
  expect(all(".grid li").map((li) => li.dataset.game)).not.toContain("steam:turbo-taupe");
});

test("mentions : une par boutique, hors d'« À propos »", async () => {
  await open("active", {}, "reglages");
  const rights = all("footer p").map((p) => p.textContent!);
  expect(rights).toHaveLength(4);
  for (const [i, owner] of ["Epic Games, Inc.", "GOG sp. z o.o.", "Valve Corporation"].entries()) expect(rights[i]).toContain(owner);
  expect(rights[3]).toContain("Razzia n’est affilié à aucune d’elles");
  expect(all(".end section")[0]!.textContent).not.toMatch(/Valve|affilié/);
  expect(text()).not.toMatch(/humble/i);
});

test("À propos : le projet et le signalement s'ouvrent par une adresse que l'interface ne connaît pas", async () => {
  const api = await open("active", {}, "reglages");
  await press("Projet sur GitHub");
  await press("Signaler un bug");
  expect(api.calls).toEqual(["open_link project", "open_link bug"]);
  expect(text()).toContain("Le signalement est public et demande un compte GitHub.");
  expect(all('[href*="github"]')).toHaveLength(0);
});

test("démarrage avec Windows : la mémoire est dite dans l'unité de la langue", async () => {
  const words = "environ 3 Mo de mémoire et presque pas de processeur";
  await open("active", {}, "reglages");
  expect(text()).toContain(words);
  stop();
  localStorage.setItem("razzia.tutoriel", "5");
  await open("onboarding");
  expect(text()).toContain(words);
  stop();
  await setLanguage("ru");
  localStorage.clear();
  await open("active", { language: "ru" }, "reglages");
  expect(text()).toMatch(/3 МБ/);
});

test("À propos : la version du programme, ou rien si elle est inconnue", async () => {
  const api = await open("active", {}, "reglages");
  expect(all(".version")[0]!.textContent).toBe("Razzia 1.0.0");
  stop();
  api.getVersion = async () => { throw "internal"; };
  stop = connect(api);
  await settle();
  expect(app.version).toBe("");
  expect(app.problem).toBeNull();
});

const notice = () => all(".side .update")[0]!;

test("mise à jour : visible depuis chaque écran, refus expliqué", async () => {
  const api = await open("update");
  for (const name of [...ROUTES.map((r) => r.name), "jeu/gog:memento-quest"]) {
    await go(name);
    expect(notice().textContent).toContain("Razzia 1.1.0 est disponible");
  }
  notice().querySelector("button")!.click();
  await settle();
  expect(api.calls).toEqual(["install_update"]);
  // Sur une fiche ouverte aussi.
  expect(all(".problem")[0]!.textContent).toContain("La mise à jour a été refusée");
  expect(notice().querySelector("button")!.getAttribute("aria-disabled")).toBe("false");
  stop();
  await open("update", { fail: "claim_pending" });
  notice().querySelector("button")!.click();
  await settle();
  expect(text()).toContain("Un ajout n’est pas encore confirmé");
});

test("mise à jour : elle attend la fin d'un ajout, et n'est pas lancée deux fois", async () => {
  for (const options of [{ account: { epic: "busy" } }, { update: { stage: "searching" } }] as Options[]) {
    const api = await open("update", options);
    expect(notice().textContent).toContain("Possible dès la fin de l’opération en cours");
    notice().querySelector("button")!.click();
    expect(api.calls).toEqual([]);
    stop();
  }
  await open("claiming", { update: { available: "1.1.0" } });
  expect(notice().textContent).toContain("Possible dès la fin");
  stop();
  const api = await open("update", { delay: 30 });
  notice().querySelector("button")!.focus();
  notice().querySelector("button")!.click();
  await settle();
  expect(notice().textContent).toContain("Téléchargement de Razzia 1.1.0");
  expect(button("Contrôler").getAttribute("aria-disabled")).toBe("true");
  expect(document.activeElement?.textContent).toContain("Mettre à jour");
  notice().querySelector("button")!.click();
  expect(api.calls).toEqual(["install_update"]);
  await new Promise((done) => setTimeout(done, 40));
  stop();
  await open("update", { update: { stage: "installing" } });
  expect(notice().textContent).toContain("Installation, Razzia va redémarrer");
});

test("À propos : rechercher une mise à jour, ou couper la recherche", async () => {
  const api = await open("active", { latest: true }, "reglages");
  expect(notice().textContent!.trim()).toBe("");
  await press("Rechercher une mise à jour");
  expect(text()).toContain("Razzia est à jour");
  all("#updates")[0]!.click();
  await settle();
  expect(api.snapshot().settings.search_updates).toBe(false);
  stop();
  await open("active", {}, "reglages");
  await press("Rechercher une mise à jour");
  expect(notice().textContent).toContain("Razzia 1.1.0 est disponible");
  expect(all("main .update button")).toHaveLength(1);
});

test("mise à jour impossible : tout est masqué, sauf la version", async () => {
  await open("active", { update: null }, "reglages");
  expect(all(".update, .updates")).toHaveLength(0);
  expect(text()).not.toContain("mise à jour");
  expect(text()).toContain("Razzia 1.0.0");
});

test("un DLC n'est jamais appelé « jeu »", async () => {
  await open("active", { dlc: true, waiting: "steam", mode: { steam: "notify" } });
  const title = () => all(".lead-title")[0]!.textContent!.replace(/\s/g, " ");
  expect(title()).toBe("À vous d’ajouter : 1 DLC");
  stop();
  await open("active", { dlc: true, waiting: "steam", mode: { steam: "notify" } }, "historique");
  expect(all("main header p")[0]!.textContent).toMatch(/^\d+ jeux( et \d+ DLC)?$|^\d+ jeux récupérés$/);
});

test("base illisible : une mise à jour reste possible, sur toutes les adresses", async () => {
  for (const route of ["accueil", "reglages"]) {
    const api = await open("update", { load: "storage", delay: 20 }, route);
    await new Promise((done) => setTimeout(done, 40));
    expect(text()).toContain("Les données de Razzia sont illisibles");
    expect(text()).toContain("Razzia 1.1.0 est disponible");
    expect(text()).not.toMatch(/supprimer|effacer/i);
    await press("Mettre à jour");
    expect(text()).toContain("Téléchargement de Razzia 1.1.0");
    await new Promise((done) => setTimeout(done, 40));
    expect(text()).toContain("La mise à jour a été refusée");
    expect(api.calls).toEqual(["search_update", "install_update"]);
    stop();
  }
});

test("base illisible : à jour, sans mise à jour possible, ou hors ligne", async () => {
  for (const options of [{ latest: true }, { update: null }] as Options[]) {
    await open("update", { load: "storage", ...options });
    expect(all("button").map((b) => b.textContent!.trim()).filter((label) => /jour|Réessayer/.test(label))).toEqual(["Réessayer"]);
    expect(app.problem).toBeNull();
    stop();
  }
  const api = await open("offline", { load: "storage" });
  expect(text()).toContain("Razzia n’a pas pu joindre GitHub.");
  api.searchUpdate = async () => "1.1.0";
  await press("Rechercher une mise à jour");
  expect(text()).toContain("Razzia 1.1.0 est disponible");
});

test("base illisible : une recherche déjà en cours est attendue", async () => {
  const api = fakeApi("update", { load: "storage" });
  let turn = 0;
  api.searchUpdate = async () => {
    if (turn++ === 0) throw "busy";
    return "1.1.0";
  };
  await open("update");
  stop();
  vi.useFakeTimers();
  stop = connect(api);
  await vi.advanceTimersByTimeAsync(10);
  expect(app.rescue).toBeNull();
  await vi.advanceTimersByTimeAsync(3_000);
  expect(app.rescue).toEqual({ version: "1.1.0" });
  vi.useRealTimers();
});

const STEAM = "jeu/steam:turbo-taupe";
const GOG = "jeu/gog:memento-quest";
const film = () => all(".film .film, li.film > div")[0]!;

test("bande-annonce : à la première place, et rien n'est chargé avant le clic", async () => {
  await open("active", {}, STEAM);
  expect(all(".shots li")[0]!.classList.contains("film")).toBe(true);
  expect(all("video, iframe")).toHaveLength(0);
  expect(text()).not.toContain("Vidéo YouTube");
  await press("Lire la bande-annonce");
  const video = document.querySelector("video")!;
  expect(video.getAttribute("src")).toBe("/fictif/bande-annonce.m3u8");
  expect(video.controls).toBe(true);
  expect(video.getAttribute("preload")).toBe("none");
  // Choisir une capture arrête la vidéo.
  all(".shots li:nth-child(2) button")[0]!.click();
  await settle();
  expect(all("video")).toHaveLength(0);
  stop();
  await open("active", {}, "jeu/epic:les-jardins-de-brume");
  expect(all(".film")).toHaveLength(0);
});

test("bande-annonce : vidéo impossible à lire, puis nouvel essai", async () => {
  await open("active", {}, STEAM);
  await press("Lire la bande-annonce");
  document.querySelector("video")!.dispatchEvent(new Event("error"));
  await settle();
  expect(all("video")).toHaveLength(0);
  expect(film().textContent).toContain("La vidéo ne peut pas être lue ici.");
  expect(document.activeElement?.textContent).toContain("Lire la bande-annonce");
  await press("Lire la bande-annonce");
  expect(film().textContent).not.toContain("ne peut pas");
  await go("accueil");
  expect(all("video")).toHaveLength(0);
});

test("bande-annonce YouTube : domaine sans cookie, page enfermée, fin et erreur entendues", async () => {
  await open("active", {}, GOG);
  expect(film().textContent).toContain("Vidéo YouTube");
  expect(document.body.innerHTML).not.toMatch(/youtube\.com|youtube-nocookie|ytimg/);
  const say = async (data: object, origin = "https://www.youtube-nocookie.com") => {
    const source = document.querySelector("iframe")!.contentWindow;
    dispatchEvent(Object.assign(new Event("message"), { origin, source, data: JSON.stringify(data) }));
    await settle();
  };
  for (const [message, words] of [[{ event: "onStateChange", info: 0 }, ""], [{ event: "onError", info: 153 }, "La vidéo ne peut pas être lue ici."]] as const) {
    await press("Lire la bande-annonce");
    const frame = document.querySelector("iframe")!;
    expect(frame.getAttribute("src")).toMatch(/^https:\/\/www\.youtube-nocookie\.com\/embed\/fictif-0000\?/);
    expect(frame.getAttribute("sandbox")).not.toMatch(/popups|top-navigation|forms/);
    await say(message, "https://exemple.com");
    expect(all("iframe")).toHaveLength(1);
    await say(message);
    expect(all("iframe")).toHaveLength(0);
    expect(all(".failed")[0]!.textContent).toBe(words);
  }
});

test("bande-annonce : un identifiant douteux n'est jamais ouvert", async () => {
  for (const video_id of ["../../evil", "abc", "abcdefghijk?x"]) {
    await open("active", { trailer: { kind: "youtube", video_id } }, GOG);
    expect(all(".film")).toHaveLength(0);
    stop();
  }
});

const HIDE = "Ne plus afficher";
const lead = () => all(".lead-title")[0]!.textContent!.replace(/\s/g, " ");
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const cards = () => all(".home [data-game]").map((card) => card.dataset.game);

test("masquer : la carte part, le titre suit, le clavier passe à la suivante, puis on annule", async () => {
  const api = await open("action_required");
  const [first, second, third] = cards();
  await press(HIDE);
  await wait(40);
  expect(api.calls).toEqual([`dismiss_offer ${first}`]);
  expect(cards()).not.toContain(first);
  expect(cards()[0]).toBe(second);
  expect(lead()).toContain("6 jeux");
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(second);
  expect(all(".hidden-note [role=status]")[0]!.textContent).toMatch(/^Masqué.: Les Jardins de Brume$/);
  // Dans la liste aussi : la ligne suivante.
  const row = all(`[data-game="${third}"] button`).find((b) => b.textContent!.includes(HIDE))!;
  const after = cards()[cards().indexOf(third) + 1];
  row.focus();
  row.click();
  await wait(40);
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(after);
  all(".hidden-note button")[0]!.click();
  await wait(60);
  expect(api.calls.at(-1)).toBe(`restore_offer ${third}`);
  expect(cards()).toContain(third);
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(third);
  expect(all(".hidden-note button")).toHaveLength(0);
});

test("masquer un échec, le dernier compris, et annuler au clavier", async () => {
  await open("failures");
  const before = cards();
  while (all(".failed button").some((b) => b.textContent!.includes(HIDE))) {
    all(".failed button").find((b) => b.textContent!.includes(HIDE))!.click();
    await wait(40);
  }
  expect(all(".failed")).toHaveLength(0);
  expect(lead()).not.toContain("ajouté");
  expect(document.activeElement).not.toBe(document.body);
  dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, cancelable: true }));
  await wait(60);
  expect(all(".failed li")).toHaveLength(1);
  expect(before).toEqual(expect.arrayContaining(cards()));
});

test("masquer depuis la fiche la referme, et le clavier continue dans la liste", async () => {
  await open("action_required");
  const [first, second] = cards();
  await go(`jeu/${encodeURIComponent(first!)}`);
  all(".sheet button").find((b) => b.textContent!.includes(HIDE))!.click();
  await wait(700);
  expect(location.hash).toBe("#/accueil");
  expect(cards()[0]).toBe(second);
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(second);
});

test("masquer : refusé, rien ne part ; un jeu qui attend une connexion ne se masque pas", async () => {
  await open("action_required", { fail: "busy" });
  const before = cards();
  await press(HIDE);
  expect(cards()).toEqual(before);
  expect(text()).toContain("Une opération est déjà en cours");
  expect(all(".hidden-note button")).toHaveLength(0);
  stop();
  // Un abonnement à retirer non plus : le jeu est déjà là.
  await open("action_required");
  const reminder = all(".home [data-game]").find((card) => card.textContent!.includes("vous a abonné"))!;
  expect(reminder.textContent).not.toContain(HIDE);
  stop();
  await open("active", { waiting: "epic", account: { epic: "disconnected" } });
  expect(all(".focus")).toHaveLength(1);
  expect(all("button").some((b) => b.textContent!.includes(HIDE))).toBe(false);
});

test("« Masqué » part après dix secondes, sauf sous la souris", async () => {
  await open("action_required");
  await press(HIDE);
  await wait(40);
  const note = all(".hidden-note")[0]!;
  vi.useFakeTimers();
  note.dispatchEvent(new Event("pointerenter"));
  await vi.advanceTimersByTimeAsync(15_000);
  expect(app.hidden).not.toBeNull();
  note.dispatchEvent(new Event("pointerleave"));
  await vi.advanceTimersByTimeAsync(9_000);
  expect(app.hidden).not.toBeNull();
  await vi.advanceTimersByTimeAsync(1_500);
  expect(app.hidden).toBeNull();
  vi.useRealTimers();
});

test("mise à jour injoignable : GitHub est nommé, pas le réseau ; ailleurs, rien ne change", async () => {
  await open("active", { fail: "offline" }, "reglages");
  await press("Rechercher une mise à jour");
  expect(text()).toContain("Razzia n’a pas pu joindre GitHub. Réessayez plus tard.");
  expect(text()).not.toContain("Pas de connexion à internet");
  // Hors de la page qui défile : il ne couvre aucun réglage.
  expect(all(".problem")[0]!.closest(".page")).toBeNull();
  await press("Signaler un bug");
  expect(text()).toContain("Pas de connexion à internet");
  stop();
  await open("update", { fail: "offline" });
  notice().querySelector("button")!.click();
  await settle();
  expect(all(".problem")).toHaveLength(1);
  expect(all(".problem")[0]!.textContent).toContain("joindre GitHub");
});

test("fréquence des contrôles : chaque démarrage compte aussi", async () => {
  await open("active", {}, "reglages");
  expect(document.getElementById(all("#interval")[0]!.getAttribute("aria-describedby")!)!.textContent).toBe("Et à chaque démarrage de Razzia.");
});
