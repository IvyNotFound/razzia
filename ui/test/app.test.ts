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
  if (!found) throw new Error(`missing button: ${label}`);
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
async function open(scenario: string, options: Options = {}, route = "home") {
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
  clearFilter(filters.home);
  clearFilter(filters.history);
  vi.stubGlobal("scrollTo", () => {});
});
afterEach(() => {
  stop();
  expect(warnings).toEqual([]);
});

test.each(Object.keys(FIXTURES))("%s: every screen renders", async (scenario) => {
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

test("clicking a notification changes the screen", async () => {
  await open("active");
  await go("accounts");
  expect(all("h1")[0]!.textContent).toBe("Comptes");
  expect(all('nav [aria-current="page"]').map((a) => a.textContent)).toEqual([expect.stringContaining("Comptes")]);
  await go("whatever");
  expect(all("h1")[0]!.textContent).toBe("Accueil");
});

test("loading, then a startup error with a retry", async () => {
  await open("active", { load: "wait" });
  expect(text()).toContain("Ouverture de Razzia");
  stop();
  const api = await open("active", { load: "storage" });
  expect(text()).toContain("Les données de Razzia sont illisibles");
  api.getSnapshot = async () => api.snapshot();
  await press("Réessayer");
  expect(text()).toContain("Tout est à jour");
});

test("the most urgent action comes first, then the next one", async () => {
  const api = await open("action_required");
  expect(all("#todo")[0]!.textContent).toBe("Epic demande une vérification anti-robot");
  await press("Ouvrir Epic");
  expect(api.calls).toEqual(["open_offer epic:the-mist-gardens"]);
  expect(text()).toContain("6 jeux attendent");
  expect(all("#todo")[0]!.textContent).toBe("À récupérer dans Steam");
  expect(document.activeElement?.textContent).toContain("Ouvrir dans Steam");
});

test("expired session: the button leads to Accounts, except for Steam", async () => {
  await open("active", { account: { epic: "expired" } });
  expect(text()).toContain("Epic a fermé votre session");
  stop();
  const api = await open("action_required", { web: true });
  expect(text()).not.toContain("Se reconnecter");
  api.openOffer = async () => {};
  await press("Ouvrir Steam");
  expect(text()).toContain("Razzia ne voit pas votre bibliothèque Steam");
});

test("missing account: the game at risk needs action, and is not “up to date”", async () => {
  const api = await open("active", { account: { gog: "disconnected" } });
  expect(text()).not.toContain("Tout est à jour");
  await press("Se connecter");
  expect(api.calls).toEqual(["login gog"]);
});

test("window closed with no effect: it is said", async () => {
  const api = await open("action_required");
  api.openOffer = async () => {};
  await press("Ouvrir Epic");
  expect(all('[role="alert"]')[0]!.textContent).toContain("n’a pas vu de changement");
});

test("the focus keeps its place when a button disappears", async () => {
  await open("active", {}, "accounts");
  await press("Se déconnecter : Epic");
  await press("Effacer et se déconnecter");
  expect(document.activeElement?.textContent).toContain("Se connecter : Epic");
  await press("Pause");
  expect(document.activeElement?.textContent).toContain("Reprendre");
});

test("ended offer or subscription: no false deadline", async () => {
  const api = await open("action_required");
  api.now = () => Date.parse("2027-01-02T10:00:00Z");
  await press("Pause");
  expect(text()).toContain("Offre terminée : 27 déc., 22:00");
  expect(text()).not.toMatch(/[Ee]ncore terminé/);
});

test("“I added it”: only where Razzia does not see the game", async () => {
  const shown = () => all("button").filter((b) => b.textContent!.includes("Je l’ai ajouté")).length;
  await open("action_required");
  expect(shown()).toBe(2); // the two from Steam; neither Epic nor GOG, connected in automatic mode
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

test("notify only: the user adds the game", async () => {
  await open("active", { mode: { gog: "notify" } });
  expect(text()).toContain("Un jeu à récupérer vous-même");
  expect(text()).toContain("Gratuit sur GOG, à vous de l’ajouter");
});

test("a refused command is explained, and the message closes", async () => {
  await open("active", { fail: "busy" });
  await press("Contrôler");
  expect(all('[role="alert"]')[0]!.textContent).toContain("Une opération est déjà en cours");
  all('[aria-label="Fermer ce message"]')[0]!.click();
  await settle();
  expect(all('[role="alert"]')).toHaveLength(0);
});

test("offline: checking is blocked", async () => {
  const api = await open("offline");
  expect(button("Contrôler").getAttribute("aria-disabled")).toBe("true");
  await press("Contrôler");
  expect(api.calls).toEqual([]);
});

test("logging out warns and waits for a confirmation", async () => {
  const api = await open("active", {}, "accounts");
  await press("Se déconnecter : Epic");
  expect(all("dialog")[0]!.textContent).toContain("efface de ce PC votre session");
  await press("Annuler");
  expect(api.calls).toEqual([]);
  await press("Se déconnecter : Epic");
  await press("Effacer et se déconnecter");
  expect(api.calls).toEqual(["logout epic"]);
  expect(text()).toContain("Non connecté");
});

test("settings: saved at once, in order", async () => {
  const api = await open("active", {}, "settings");
  all("#autostart")[0]!.click();
  all("#acquired")[0]!.click();
  await settle();
  expect(api.calls).toHaveLength(2);
  expect(api.snapshot().settings).toMatchObject({ autostart: false, notify_acquired: false, notify_action: true });
  expect(text()).toContain("Enregistré");
});

test("refused setting: the previous value returns", async () => {
  await open("active", { fail: "invalid_settings" }, "settings");
  const box = all("#autostart")[0] as HTMLInputElement;
  box.click();
  await settle();
  expect(box.checked).toBe(true);
  expect(text()).toContain("Vos réglages précédents sont conservés");
});

test("About: active link to GamerPower", async () => {
  await open("active", {}, "settings");
  expect(all('a[href="https://www.gamerpower.com/"]')).toHaveLength(1);
});

test("tutorial: seven steps, nothing opens without a click", async () => {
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

test("tutorial: skipping leads to Home and opens nothing", async () => {
  const api = await open("onboarding");
  await press("Passer le tutoriel");
  expect(api.snapshot().settings.onboarding_done).toBe(true);
  expect(api.calls).toHaveLength(1);
  expect(text()).toContain("Aucune boutique n’est connectée");
});

test("tutorial: closed midway, it resumes at the same place with its logins", async () => {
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

test("tutorial: login cancelled, failed, in progress", async () => {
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

test("tutorial: startup choices are saved at once", async () => {
  localStorage.setItem("razzia.tutoriel", "5");
  const api = await open("onboarding");
  all("#t-autostart")[0]!.click();
  await settle();
  expect(api.snapshot().settings).toMatchObject({ autostart: false, onboarding_done: false });
});

test("Epic: what Razzia declares is said next to the mode choice", async () => {
  const said = "plus de 18 ans, accepte le contrat de licence d’Epic et la renonciation au droit de rétractation";
  const notify = () => all('input[name="mode-epic"][value="notify"]')[0]!;
  localStorage.setItem("razzia.tutoriel", "3");
  const tour = await open("onboarding");
  expect(text()).toContain(said);
  notify().click();
  await settle();
  expect(tour.snapshot().settings).toMatchObject({ onboarding_done: false, modes: { epic: "notify", gog: "auto" } });
  stop();
  const api = await open("active", {}, "settings");
  expect(text()).toContain(said);
  notify().click();
  await settle();
  expect(api.snapshot().settings.modes.epic).toBe("notify");
});

const DECLARES = "vous avez plus de 18 ans";

test("Accounts: Epic's declaration comes before the login, while it is not connected", async () => {
  for (const state of ["disconnected", "expired", "unknown", "busy"] as const) {
    await open("active", { account: { epic: state === "busy" ? "disconnected" : state } }, "accounts");
    const consent = all("#epic-consent")[0]!;
    expect(consent.textContent!.replace(/\s/g, " ")).toContain(DECLARES);
    expect(consent.compareDocumentPosition(button(": Epic")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    stop();
  }
  const api = await open("active", { account: { epic: "disconnected" } }, "accounts");
  all('input[name="mode-epic"][value="notify"]')[0]!.click();
  await settle();
  expect(api.snapshot().settings.modes.epic).toBe("notify");
  await press("Se connecter : Epic");
  expect(api.calls.at(-1)).toBe("login epic");
  expect(text()).not.toContain(DECLARES);
});

test("Home: no Epic login before the declaration was seen", async () => {
  // Never connected: always through Accounts.
  let api = await open("active", { waiting: "epic", account: { epic: "disconnected" } });
  await press("Se connecter");
  expect(api.calls).toEqual([]);
  expect(location.hash).toBe("#/accounts");
  await go("home");
  stop();

  // Expired session: through Accounts the first time, directly afterwards.
  localStorage.clear();
  api = await open("active", { waiting: "epic", account: { epic: "expired" } });
  await press("Se connecter");
  expect(api.calls).toEqual([]);
  dispatchEvent(new Event("hashchange"));
  await settle();
  expect(text()).toContain(DECLARES);
  await go("home");
  await press("Se connecter");
  expect(api.calls).toEqual(["login epic"]);
  await go("home");
  stop();

  // An offer's page also lets the user log in.
  localStorage.clear();
  api = await open("action_required", { account: { epic: "expired" } });
  await press("Ouvrir Epic");
  expect(api.calls).toEqual([]);
  expect(location.hash).toBe("#/accounts");
});

test("tutorial: reopened from Settings, it changes nothing", async () => {
  const api = await open("active", {}, "settings");
  await press("Revoir le tutoriel");
  expect(text()).toContain("1 sur 7");
  await press("Fermer le tutoriel");
  expect(all("nav")).toHaveLength(1);
  expect(api.calls).toEqual([]);
});

test("Steam only notifies: no session to watch, but a button to connect", async () => {
  await open("active", { account: { steam: "expired" } }, "accounts");
  const row = all('[data-store="steam"]')[0]!;
  expect([...row.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Se connecter : Steam"]);
  expect(row.textContent).toContain("Connectez-vous si vous préférez l’ajout automatique");
  expect(text()).not.toContain("Steam à reconnecter");
});

test("Accounts, Steam: consent turns it on and connects; nothing before, undone otherwise", async () => {
  const note = () => all("nav a")[2]!.textContent;
  for (const mode of ["notify", "off"] as const) {
    const api = await open("active", { mode: { steam: mode }, account: { steam: "disconnected" } }, "accounts");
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

test("Accounts, Steam: a failure keeps its explanation after the undo", async () => {
  const api = await open("active", { account: { steam: "disconnected" } }, "accounts");
  api.login = async () => {
    throw "login_refused";
  };
  await press("Se connecter : Steam");
  await press("Activer et se connecter");
  await settle();
  expect(api.snapshot().settings.modes.steam).toBe("notify");
  expect(all('[role="alert"]')[0]!.textContent).toContain("La connexion a été refusée");
});

test("automatic Steam: the warning first, nothing saved without consent", async () => {
  const api = await open("active", { account: { steam: "disconnected" } }, "settings");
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
  // Accepted: the reminder stays, and Steam connects like the others.
  expect(text()).toContain("Votre compte pourrait être restreint");
  await go("accounts");
  await press("Se connecter : Steam");
  expect(api.calls.at(-1)).toBe("login steam");
});

test("tutorial, automatic Steam: login succeeded, abandoned, or put off", async () => {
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

test("simulation: announced everywhere", async () => {
  for (const scenario of ["active", "onboarding"]) {
    await open(scenario, { dry: true });
    expect(text()).toContain("n’ajoute aucun jeu");
    stop();
  }
  await open("active");
  expect(text()).not.toContain("n’ajoute aucun jeu");
});

test("history: empty, in error, then read again after an addition", async () => {
  await open("empty", {}, "history");
  expect(text()).toContain("Rien de récupéré");
  stop();
  await open("active", { history: "storage" }, "history");
  expect(text()).toContain("L’historique ne s’affiche pas");
  stop();
  const api = await open("failures");
  const reload = vi.spyOn(api, "getHistory");
  await press("Ouvrir Epic");
  expect(reload).toHaveBeenCalled();
});

test("broken cover: the drawing replaces it", async () => {
  await open("active", { covers: "broken" });
  const before = all(".shelf img").length;
  expect(before).toBeGreaterThan(0);
  for (const image of all(".shelf img")) image.dispatchEvent(new Event("error"));
  await settle();
  expect(all(".shelf img")).toHaveLength(0);
  expect(all(".shelf .cover > svg")).toHaveLength(before);
});

test("the raccoon: one per screen, and it laughs when tickled", async () => {
  await open("active");
  expect(all("img.mascot")).toHaveLength(1);
  for (let i = 0; i < 5; i++) {
    expect(all("img.mascot")[0]!.className).toContain("asleep");
    all("img.mascot")[0]!.click();
    await settle();
  }
  expect(all("img.mascot")[0]!.className).toContain("laughing");
  expect(all("img.mascot")[0]!.getAttribute("alt")).toBe("");
  stop();
  for (const [scenario, options, route, pose] of [
    ["action_required", {}, "home", "hurrying"],
    ["active", { mode: { gog: "notify" } }, "home", "your_turn"],
    ["failures", {}, "home", "sorry"],
    ["checking", {}, "home", "waiting"],
    ["claiming", {}, "home", "adding"],
    ["paused", {}, "home", "paused"],
    ["offline", {}, "home", "unplugged"],
    ["empty", {}, "home", "lost"],
    ["active", {}, "history", "collection"],
    ["empty", {}, "history", "lost"],
    ["active", {}, "settings", "thinking"],
  ] as const) {
    await open(scenario, options, route);
    expect(all("img.mascot").map((i) => i.className.split(" ").find((c) => !["mascot", "pose", "big"].includes(c)))).toEqual([pose]);
    stop();
  }
  await open("active");
});

test("no v-html, and no style written in a template", () => {
  const sources = import.meta.glob<string>("../src/**/*.vue", { eager: true, query: "?raw", import: "default" });
  expect(Object.keys(sources).length).toBeGreaterThan(10);
  for (const source of Object.values(sources)) expect(source).not.toMatch(/v-html|innerHTML|[\s"]style="/);
});

test("language: chosen in Settings, applied at once and saved", async () => {
  const api = await open("active", {}, "settings");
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

test("language: offered from the first tutorial screen", async () => {
  const api = await open("onboarding");
  const select = all("#language")[0] as HTMLSelectElement;
  select.value = "ja";
  select.dispatchEvent(new Event("change"));
  await vi.waitFor(() => expect(document.documentElement.lang).toBe("ja"));
  expect(api.snapshot().settings).toMatchObject({ language: "ja", onboarding_done: false });
});

test("title bar: three named buttons, no error outside Tauri", async () => {
  await open("active");
  const buttons = all(".bar button");
  expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual(["Réduire", "Agrandir", "Fermer"]);
  for (const b of buttons) b.click();
  expect(all("[data-tauri-drag-region]")).toHaveLength(1);
  dispatchEvent(new Event("blur"));
  await settle();
  expect(all(".bar")[0]!.className).toContain("asleep");
});

test("scenery: one place per screen, and the state of Razzia wins over the place's pose", async () => {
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
  expect(await seen("active")).toEqual(["island asleep", "burrow collection", "cabin connected", "workshop thinking"]);
  expect(await seen("paused")).toEqual(["island paused", "burrow paused", "cabin paused", "workshop paused"]);
});

test("game page: the card opens it, Escape and the button return to the list", async () => {
  const back = vi.spyOn(history, "back").mockImplementation(() => void (location.hash = "#/home"));
  const api = await open("active");
  const link = all('[data-game="gog:memento-quest"] a')[0] as HTMLAnchorElement;
  expect(link.getAttribute("href")).toBe("#/game/gog%3Amemento-quest");
  // A mystery game has nothing to show.
  expect(all(".upcoming a")).toHaveLength(0);
  for (const leave of [() => press("Retour"), async () => void dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))]) {
    location.hash = "#/game/gog%3Amemento-quest";
    dispatchEvent(new Event("hashchange"));
    await settle();
    await settle();
    expect(all(".sheet h1")[0]!.textContent).toBe("Memento Quest");
    expect(text()).toContain("The mist has settled");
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

test("game page: what Razzia knows shows before the answer, then each gap is explained", async () => {
  const cases: [Options, string][] = [
    [{ sheet: "wait" }, "Chargement de la fiche"],
    [{ sheet: "empty" }, "La boutique n’en dit pas plus"],
    [{ sheet: "partial" }, "Elder Tree Studio"],
    [{ sheet: "offline" }, "Pas de connexion à internet"],
    [{ sheet: "internal" }, "Les informations de la boutique ne s’affichent pas"],
  ];
  for (const [options, words] of cases) {
    await open("active", options);
    await go("game/gog%3Amemento-quest");
    await settle();
    expect(text()).toContain("encore 1 j 17 h GOG");
    expect(text()).toContain(words);
    expect(button("Ouvrir sur GOG")).toBeTruthy();
    await go("home");
    stop();
  }
  await open("active");
  await go("game/epic%3Anothing");
  expect(text()).toContain("Cette offre n’existe plus");
  await go("home");
});

test("game page: the store's text is never HTML, and its language is announced", async () => {
  await open("active", { sheet: "foreign" });
  await go("game/gog%3Amemento-quest");
  await settle();
  expect(all(".story b")).toHaveLength(0);
  expect(text()).toContain("<b>Every plant has a mind of its own.</b>");
  expect(all(".story")[0]!.lang).toBe("en");
  expect(text()).toContain("Langue de la description : anglais");
  await go("home");
});

test("game page: a single action, the one for its state, and a screenshot that enlarges", async () => {
  const api = await open("action_required");
  await go("game/epic%3Athe-mist-gardens");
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
  expect(api.calls).toEqual(["open_offer epic:the-mist-gardens"]);
  await go("home");
});

test("game page: screenshots before the text, and no space reserved when there are none", async () => {
  await open("active", { sheet: "long" });
  await go("game/gog%3Amemento-quest");
  await settle();
  expect(all(".split-view")).toHaveLength(1);
  expect(all(".shots")[0]!.compareDocumentPosition(all(".story")[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(all(".story h3").map((h) => h.textContent)).toContain("FEATURES");
  expect(all(".story li")[0]!.textContent).toMatch(/^Architectural puzzles/);
  await go("home");
  stop();
  await open("active", { sheet: "no_shots", trailer: null });
  await go("game/gog%3Amemento-quest");
  await settle();
  expect(all(".split-view, .shots")).toHaveLength(0);
  expect(text()).toContain("Elder Tree Studio");
  await go("home");
});

test("filters: absent while the list is short or uniform", async () => {
  await open("active", {}, "history");
  expect(all(".filters")).toHaveLength(0);
  await go("home");
  expect(all(".filters")).toHaveLength(0);
});

test("history filters: store and genre, adjusted total, choices kept on return", async () => {
  await open("active", { games: 12 }, "history");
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
  await go("accounts");
  await go("history");
  expect(text()).toContain("Avec ces filtres");
  await press("Tout afficher");
  expect(cards()).toBe(15);
  expect(document.activeElement?.closest(".filters")).toBeTruthy();
});

test("filter with no result: it is said, with a single raccoon", async () => {
  await open("active", { games: 12 }, "history");
  filters.history.genres.push("fighting");
  await settle();
  expect(text()).toContain("Rien avec ces filtres");
  expect(all("img.mascot").map((m) => m.className)).toEqual([expect.stringContaining("lost")]);
  await press("Tout afficher");
  expect(text()).not.toContain("Rien avec ces filtres");
});

test("Home filter: a game that needs action or failed is never hidden", async () => {
  await open("failures");
  filters.home.stores.push("gog");
  await settle();
  expect(all(".failed li")).toHaveLength(5);
  stop();
  await open("action_required");
  expect(all(".focus, .rows li").length).toBe(7);
  stop();
  await open("crowded");
  expect(new Set(all(".shelf li").map((li) => li.dataset.game!.split(":")[0]))).toEqual(new Set(["gog"]));
});

test("filters: with no known genre, only stores can be chosen", async () => {
  await open("crowded", { genres: false });
  expect(all(".filters .chip")).toHaveLength(3);
});

test("Steam in its client: no false alarm, a reminder to declare the game", async () => {
  const api = await open("action_required");
  await press("Ouvrir dans Steam");
  expect(api.calls).toEqual(["open_offer steam:turbo-mole"]);
  expect(all('[role="alert"]')).toHaveLength(0);
  expect(text()).toContain("C’est fait dans Steam ? Cliquez sur « Je l’ai ajouté ».");
  await press("Je l’ai ajouté");
  expect(text()).not.toContain("C’est fait dans Steam");
  expect(text()).not.toContain("À récupérer dans Steam");
});

test("game page: the button says where the game will really open", async () => {
  const label = async (scenario: string, id: string, options: Options = {}) => {
    await open(scenario, options);
    await go(`game/${encodeURIComponent(id)}`);
    await settle();
    const found = all(".sheet .buttons button")[0]!.textContent!.trim();
    await go("home");
    stop();
    return found;
  };
  expect(await label("active", "epic:the-mist-gardens")).toBe("Ouvrir dans Epic");
  expect(await label("active", "epic:the-mist-gardens", { web: true })).toBe("Ouvrir sur Epic");
  expect(await label("active", "epic:the-mist-gardens", { clients: [] })).toBe("Ouvrir sur Epic");
  // A game that Razzia still has to add or finish stays in its own window.
  expect(await label("active", "gog:memento-quest", { clients: ["gog"] })).toBe("Ouvrir sur GOG");
  expect(await label("action_required", "epic:the-mist-gardens")).toBe("Ouvrir Epic");
});

test("DLC: option, label, base game and filter", async () => {
  const api = await open("active", { dlc: true });
  expect(all(".shelf li").map((li) => li.textContent).filter((words) => words!.includes("DLC de Turbo Mole"))).toHaveLength(1);
  await go("settings");
  all("#dlc")[0]!.click();
  await settle();
  expect(api.snapshot().settings.include_dlc).toBe(true);
  // Steam off: the box stays visible, greyed out, and keeps its choice.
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

test("tutorial: the DLC option is on the Steam step, unchecked", async () => {
  localStorage.setItem("razzia.tutoriel", "4");
  const api = await open("onboarding");
  const box = all("#dlc")[0] as HTMLInputElement;
  expect(box.checked).toBe(false);
  box.click();
  await settle();
  expect(api.snapshot().settings).toMatchObject({ include_dlc: true, onboarding_done: false });
});

test("history: read again when an identical state announces genres", async () => {
  const api = await open("active", {}, "history");
  const read = vi.spyOn(api, "getHistory");
  await api.saveSettings(structuredClone(api.snapshot().settings));
  expect(read).toHaveBeenCalledTimes(1);
});

test("game page: Epic never opens without the declaration, whatever the game's state", async () => {
  for (const [scenario, id] of [["failures", "epic:bound-for-orion"], ["active", "epic:the-mist-gardens"]] as const) {
    localStorage.clear();
    const api = await open(scenario, { web: true, account: { epic: "disconnected" } });
    await go(`game/${encodeURIComponent(id)}`);
    await settle();
    all(".sheet .buttons button")[0]!.click();
    await settle();
    expect(api.calls).toEqual([]);
    expect(location.hash).toBe("#/accounts");
    dispatchEvent(new Event("hashchange"));
    await settle();
    await go("home");
    stop();
  }
});

test("“Everything is up to date” names the automatic store that is not connected", async () => {
  await open("active", { account: { epic: "disconnected" } });
  expect(all(".side .status")[0]!.textContent).toContain("Epic n’est pas connecté");
  stop();
  await open("active", { account: { epic: "disconnected" }, mode: { epic: "notify" } });
  expect(all(".side .status")[0]!.textContent).not.toContain("Epic n’est pas connecté");
});

test("game page: retrying keeps the focus on the page, even when the history failed", async () => {
  const api = await open("active", { sheet: "internal" });
  await go("game/gog%3Amemento-quest");
  await settle();
  api.getDetails = async (id) => ({ id, title: "", description: "There.", language: "fr", developer: null, publisher: null, genres: [], genre_codes: [], released: null, screenshots: [], trailer: null });
  await press("Réessayer");
  await vi.waitFor(() => expect(document.activeElement?.closest(".sheet")).toBeTruthy());
  await go("home");
  stop();
  await open("active", { history: "storage" });
  await go("game/epic%3Anothing");
  expect(text()).toContain("Les données de Razzia sont illisibles");
  expect(all(".sheet button").map((b) => b.textContent!.trim())).toContain("Réessayer");
  await go("home");
});

test("“I added it” enters the history, and can be undone while the offer is there", async () => {
  const api = await open("action_required");
  await press("Je l’ai ajouté");
  await settle();
  expect(api.snapshot().current.find((o) => o.id === "steam:turbo-mole")).toMatchObject({ state: "already_owned", declared: true });
  await go("history");
  expect(all(".grid li").map((li) => li.dataset.game)).toContain("steam:turbo-mole");
  await go("home");
  await press("Annuler");
  await settle();
  expect(api.calls.at(-1)).toBe("unmark_owned steam:turbo-mole");
  expect(text()).toContain("Je l’ai ajouté");
  await go("history");
  expect(all(".grid li").map((li) => li.dataset.game)).not.toContain("steam:turbo-mole");
});

test("notices: one per store, outside “About”", async () => {
  await open("active", {}, "settings");
  const rights = all("footer p").map((p) => p.textContent!);
  expect(rights).toHaveLength(4);
  for (const [i, owner] of ["Epic Games, Inc.", "GOG sp. z o.o.", "Valve Corporation"].entries()) expect(rights[i]).toContain(owner);
  expect(rights[3]).toContain("Razzia n’est affilié à aucune d’elles");
  expect(all(".end section")[0]!.textContent).not.toMatch(/Valve|affilié/);
  expect(text()).not.toMatch(/humble/i);
});

test("About: the project and the bug report open through an address the interface does not know", async () => {
  const api = await open("active", {}, "settings");
  await press("Projet sur GitHub");
  await press("Signaler un bug");
  expect(api.calls).toEqual(["open_link project", "open_link bug"]);
  expect(text()).toContain("Le signalement est public et demande un compte GitHub.");
  expect(all('[href*="github"]')).toHaveLength(0);
});

test("start with Windows: the memory is given in the language's unit", async () => {
  const words = "moins de 10 Mo de mémoire et presque pas de processeur";
  await open("active", {}, "settings");
  expect(text()).toContain(words);
  stop();
  localStorage.setItem("razzia.tutoriel", "5");
  await open("onboarding");
  expect(text()).toContain(words);
  stop();
  await setLanguage("ru");
  localStorage.clear();
  await open("active", { language: "ru" }, "settings");
  expect(text()).toMatch(/менее 10 МБ/);
});

test("About: the program's version, or nothing if unknown", async () => {
  const api = await open("active", {}, "settings");
  expect(all(".version")[0]!.textContent).toBe("Razzia 1.0.0");
  stop();
  api.getVersion = async () => { throw "internal"; };
  stop = connect(api);
  await settle();
  expect(app.version).toBe("");
  expect(app.problem).toBeNull();
});

const notice = () => all(".side .update")[0]!;

test("update: visible from every screen, refusal explained", async () => {
  const api = await open("update");
  for (const name of [...ROUTES.map((r) => r.name), "game/gog:memento-quest"]) {
    await go(name);
    expect(notice().textContent).toContain("Razzia 1.1.0 est disponible");
  }
  notice().querySelector("button")!.click();
  await settle();
  expect(api.calls).toEqual(["install_update"]);
  // On an open game page too.
  expect(all(".problem")[0]!.textContent).toContain("La mise à jour a été refusée");
  expect(notice().querySelector("button")!.getAttribute("aria-disabled")).toBe("false");
  stop();
  await open("update", { fail: "claim_pending" });
  notice().querySelector("button")!.click();
  await settle();
  expect(text()).toContain("Un ajout n’est pas encore confirmé");
});

test("update: it waits for an addition to finish, and does not start twice", async () => {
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

test("About: search for an update, or turn the search off", async () => {
  const api = await open("active", { latest: true }, "settings");
  expect(notice().textContent!.trim()).toBe("");
  await press("Rechercher une mise à jour");
  expect(text()).toContain("Razzia est à jour");
  const alone = all("#install-updates")[0] as HTMLInputElement;
  expect([alone.checked, alone.disabled]).toEqual([true, false]);
  alone.click();
  await settle();
  expect(api.snapshot().settings.install_updates).toBe(false);
  all("#updates")[0]!.click();
  await settle();
  expect(api.snapshot().settings.search_updates).toBe(false);
  // Without a search, there is nothing to install.
  expect(alone.disabled).toBe(true);
  stop();
  await open("active", {}, "settings");
  await press("Rechercher une mise à jour");
  expect(notice().textContent).toContain("Razzia 1.1.0 est disponible");
  expect(all("main .update button")).toHaveLength(1);
});

test("update not possible: everything is hidden except the version", async () => {
  await open("active", { update: null }, "settings");
  expect(all(".update, .updates")).toHaveLength(0);
  expect(text()).not.toContain("mise à jour");
  expect(text()).toContain("Razzia 1.0.0");
});

test("a DLC is never called a game", async () => {
  await open("active", { dlc: true, waiting: "steam", mode: { steam: "notify" } });
  const title = () => all(".lead-title")[0]!.textContent!.replace(/\s/g, " ");
  expect(title()).toBe("À vous d’ajouter : 1 DLC");
  stop();
  await open("active", { dlc: true, waiting: "steam", mode: { steam: "notify" } }, "history");
  expect(all("main header p")[0]!.textContent).toMatch(/^\d+ jeux( et \d+ DLC)?$|^\d+ jeux récupérés$/);
});

test("unreadable database: an update stays possible, on every address", async () => {
  for (const route of ["home", "settings"]) {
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

test("unreadable database: up to date, no update possible, or offline", async () => {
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

test("unreadable database: a search already running is waited for", async () => {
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

const STEAM = "game/steam:turbo-mole";
const GOG = "game/gog:memento-quest";
const film = () => all(".film .film, li.film > div")[0]!;

test("trailer: in first place, and nothing loads before the click", async () => {
  await open("active", {}, STEAM);
  expect(all(".shots li")[0]!.classList.contains("film")).toBe(true);
  expect(all("video, iframe")).toHaveLength(0);
  expect(text()).not.toContain("Vidéo YouTube");
  await press("Lire la bande-annonce");
  const video = document.querySelector("video")!;
  expect(video.getAttribute("src")).toBe("/fake/trailer.m3u8");
  expect(video.controls).toBe(true);
  expect(video.getAttribute("preload")).toBe("none");
  // Choosing a screenshot stops the video.
  all(".shots li:nth-child(2) button")[0]!.click();
  await settle();
  expect(all("video")).toHaveLength(0);
  stop();
  await open("active", {}, "game/epic:the-mist-gardens");
  expect(all(".film")).toHaveLength(0);
});

test("trailer: unplayable video, then a retry", async () => {
  await open("active", {}, STEAM);
  await press("Lire la bande-annonce");
  document.querySelector("video")!.dispatchEvent(new Event("error"));
  await settle();
  expect(all("video")).toHaveLength(0);
  expect(film().textContent).toContain("La vidéo ne peut pas être lue ici.");
  expect(document.activeElement?.textContent).toContain("Lire la bande-annonce");
  await press("Lire la bande-annonce");
  expect(film().textContent).not.toContain("ne peut pas");
  await go("home");
  expect(all("video")).toHaveLength(0);
});

test("YouTube trailer: cookieless domain, sandboxed page, end and error heard", async () => {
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
    expect(frame.getAttribute("src")).toMatch(/^https:\/\/www\.youtube-nocookie\.com\/embed\/fake-000000\?/);
    expect(frame.getAttribute("sandbox")).not.toMatch(/popups|top-navigation|forms/);
    await say(message, "https://example.com");
    expect(all("iframe")).toHaveLength(1);
    await say(message);
    expect(all("iframe")).toHaveLength(0);
    expect(all(".failed")[0]!.textContent).toBe(words);
  }
});

test("trailer: a suspicious id is never opened", async () => {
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

test("hide: the card leaves, the title follows, the focus moves to the next one, then it is undone", async () => {
  const api = await open("action_required");
  const [first, second, third] = cards();
  await press(HIDE);
  await wait(40);
  expect(api.calls).toEqual([`dismiss_offer ${first}`]);
  expect(cards()).not.toContain(first);
  expect(cards()[0]).toBe(second);
  expect(lead()).toContain("6 jeux");
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(second);
  expect(all(".hidden-note [role=status]")[0]!.textContent).toMatch(/^Masqué.: The Mist Gardens$/);
  // In the list too: the next row.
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

test("hide a failure, including the last one, and undo with the keyboard", async () => {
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

test("hiding from the game page closes it, and the focus continues in the list", async () => {
  await open("action_required");
  const [first, second] = cards();
  await go(`game/${encodeURIComponent(first!)}`);
  all(".sheet button").find((b) => b.textContent!.includes(HIDE))!.click();
  await wait(700);
  expect(location.hash).toBe("#/home");
  expect(cards()[0]).toBe(second);
  expect(document.activeElement?.closest("[data-game]")?.getAttribute("data-game")).toBe(second);
});

test("hide: when refused, nothing leaves; a game waiting for a login cannot be hidden", async () => {
  await open("action_required", { fail: "busy" });
  const before = cards();
  await press(HIDE);
  expect(cards()).toEqual(before);
  expect(text()).toContain("Une opération est déjà en cours");
  expect(all(".hidden-note button")).toHaveLength(0);
  stop();
  // Nor can a subscription to remove: the game is already there.
  await open("action_required");
  const reminder = all(".home [data-game]").find((card) => card.textContent!.includes("vous a abonné"))!;
  expect(reminder.textContent).not.toContain(HIDE);
  stop();
  await open("active", { waiting: "epic", account: { epic: "disconnected" } });
  expect(all(".focus")).toHaveLength(1);
  expect(all("button").some((b) => b.textContent!.includes(HIDE))).toBe(false);
});

test("the “hidden” note leaves after ten seconds, except under the mouse", async () => {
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

test("update unreachable: GitHub is named, not the network; elsewhere nothing changes", async () => {
  await open("active", { fail: "offline" }, "settings");
  await press("Rechercher une mise à jour");
  expect(text()).toContain("Razzia n’a pas pu joindre GitHub. Réessayez plus tard.");
  expect(text()).not.toContain("Pas de connexion à internet");
  // Outside the scrolling page: it covers no setting.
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

test("check interval: each startup counts too", async () => {
  await open("active", {}, "settings");
  expect(document.getElementById(all("#interval")[0]!.getAttribute("aria-describedby")!)!.textContent).toBe("Et à chaque démarrage de Razzia.");
});
