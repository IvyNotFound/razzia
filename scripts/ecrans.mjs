// Parcourt l'interface dans la vraie fenêtre WebView2 du build release, sous la CSP livrée, avec
// FakeApi : `node scripts/ecrans.mjs [dossier de captures]`. Données jetables, aucun accès aux boutiques.
// À lancer sur un vrai poste : sur la machine de CI, WebView2 n'ouvre pas son port de débogage.
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const EXE = path.join(import.meta.dirname, "../target/release/razzia.exe");
const SHOTS = process.argv[2];
const SCENARIOS = ["active", "action_required", "failures", "checking", "claiming", "paused", "offline", "empty", "crowded", "onboarding"];
const failures = [];
const check = (what, ok, detail = "") => {
  console.log(`${ok ? "ok    " : "ÉCHEC "} ${what}${ok || detail === "" ? "" : ` : ${detail}`}`);
  if (!ok) failures.push(what);
};

async function freePort() {
  const server = net.createServer().listen(0, "127.0.0.1");
  await new Promise((done) => server.once("listening", done));
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

async function until(what, probe, seconds = 20) {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    const value = await probe();
    if (value) return value;
    if (Date.now() > end) throw new Error(`délai dépassé : ${what}`);
    await sleep(50);
  }
}

/** La fenêtre de l'application, pilotée par le protocole de débogage de WebView2. */
async function open(scenario) {
  const data = fs.mkdtempSync(path.join(os.tmpdir(), "razzia-ecrans-"));
  const port = await freePort();
  const child = spawn(EXE, [], {
    env: { ...process.env, RAZZIA_DATA_DIR: data, RAZZIA_SCENARIO: scenario, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  const close = async () => {
    const gone = child.exitCode === null ? new Promise((done) => child.once("exit", done)) : null;
    child.kill();
    await gone;
    // WebView2 rend ses fichiers un peu après la fin de l'application.
    fs.rmSync(data, { recursive: true, force: true, maxRetries: 50, retryDelay: 200 });
  };
  try {
    const target = await until("fenêtre WebView2", () =>
      fetch(`http://127.0.0.1:${port}/json`).then(async (r) => (await r.json()).find((t) => t.type === "page"), () => null));
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((done, fail) => ((socket.onopen = done), (socket.onerror = fail)));
    const waiting = new Map();
    const problems = [];
    let id = 0;
    socket.onmessage = ({ data }) => {
      const m = JSON.parse(data);
      if (m.id) return void waiting.get(m.id)?.(m);
      if (m.method === "Runtime.exceptionThrown") problems.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
      if (m.method === "Log.entryAdded" && m.params.entry.level === "error") problems.push(m.params.entry.text);
    };
    const send = (method, params = {}) =>
      new Promise((done, fail) => {
        waiting.set(++id, (m) => (m.error ? fail(new Error(m.error.message)) : done(m.result)));
        socket.send(JSON.stringify({ id, method, params }));
      });
    const js = async (expression) => {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    };
    await send("Runtime.enable");
    await send("Log.enable");
    await send("Page.enable");
    await send("Page.addScriptToEvaluateOnNewDocument", {
      source: "window.__csp = []; addEventListener('securitypolicyviolation', e => __csp.push(e.violatedDirective + ' ' + e.blockedURI));",
    });
    // Affichage normal d'abord, tel que l'utilisateur le voit : recharger une page encore vide annulerait
    // son ouverture.
    const shown = () => js("location.host === 'tauri.localhost' && document.readyState === 'complete' && !!document.querySelector('main h1')").catch(() => false);
    await until("première ouverture", shown);
    await send("Page.reload");
    await until("premier écran", () => js("!!window.__csp").catch(() => false).then((ok) => ok && shown()));

    const screen = async (name) => {
      await sleep(300); // animations d'entrée
      const state = await js(`(async () => {
        await Promise.all([...document.images].map(i => i.complete || new Promise(r => { i.onload = i.onerror = r })));
        return { title: document.querySelector('main h1')?.textContent.trim() ?? '', text: document.body.innerText.length,
          broken: [...document.images].filter(i => !i.naturalWidth).map(i => i.src), csp: window.__csp.splice(0),
          styled: getComputedStyle(document.querySelector('main')).display !== 'block' || document.styleSheets.length > 0 };
      })()`);
      const wrong = [...state.broken.map((b) => `image ${b}`), ...state.csp.map((c) => `CSP ${c}`), ...problems.splice(0)];
      check(`${name} « ${state.title} »`, state.title !== "" && state.text > 40 && state.styled && wrong.length === 0, wrong.join(" ; "));
      if (SHOTS) {
        const { data } = await send("Page.captureScreenshot", { format: "png" });
        fs.mkdirSync(SHOTS, { recursive: true });
        fs.writeFileSync(path.join(SHOTS, `${name.replace(/[^a-z0-9]+/gi, "-")}.png`), Buffer.from(data, "base64"));
      }
    };
    return { js, screen, close };
  } catch (error) {
    const log = path.join(data, "journaux/razzia.log");
    console.log(fs.existsSync(log) ? fs.readFileSync(log, "utf8") : "aucun journal");
    await close();
    throw error;
  }
}

/** Le même appel que l'interface. Rend « ok », ou le code d'erreur. */
const invoke = (page, command, args = {}) =>
  page.js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).then(() => "ok", e => String(e))`);

async function commands(page) {
  const offer = await page.js("window.__TAURI_INTERNALS__.invoke('get_snapshot').then(s => s.current[0].id)");
  const steam = await page.js("window.__TAURI_INTERNALS__.invoke('get_snapshot').then(s => s.current.find(o => o.store === 'steam').id)");
  const settings = await page.js("window.__TAURI_INTERNALS__.invoke('get_snapshot').then(s => s.settings)");
  const pause = await page.js("document.body.innerText");

  // L'interface n'a pas fait cet appel : si l'écran change, c'est que l'événement est arrivé.
  check("set_paused répond", (await invoke(page, "set_paused", { paused: true })) === "ok");
  const heard = await until("événement snapshot", () => page.js("document.body.innerText.includes('En pause')"), 5).catch(() => false);
  check("l'événement snapshot met l'écran à jour", heard && !pause.includes("En pause"));
  await invoke(page, "set_paused", { paused: false });

  for (const [command, args] of [
    ["get_snapshot", {}],
    ["get_history", {}],
    ["check_now", {}],
    ["logout", { store: "epic" }],
    ["login", { store: "epic" }],
    ["save_settings", { settings }],
    ["open_offer", { offer }],
    ["mark_owned", { offer: steam }],
  ]) {
    const answer = await invoke(page, command, args);
    check(`${command} répond`, answer === "ok", answer);
  }
  const refused = await invoke(page, "open_offer", { offer: "epic:inconnue" });
  check("une erreur du contrat arrive telle quelle", refused === "unknown_offer", refused);
  const reach = await page.js("fetch('https://example.com').then(() => 'ouvert', () => 'bloqué')");
  check("la CSP bloque toute connexion extérieure", reach === "bloqué" && (await page.js("window.__csp.splice(0).length")) > 0, reach);
}

for (const scenario of SCENARIOS) {
  const page = await open(scenario);
  try {
    if (scenario === "onboarding") {
      for (let step = 1; step <= 7; step++) {
        await page.screen(`tutoriel ${step}`);
        await page.js("(document.querySelector('.buttons .quiet') ?? document.querySelector('.buttons .go')).click()");
      }
      await until("accueil après le tutoriel", () => page.js("!document.querySelector('.tour')"));
      await page.screen("accueil après le tutoriel");
      continue;
    }
    await page.screen(`accueil ${scenario}`);
    if (scenario !== "active") continue;
    for (const route of ["historique", "comptes", "reglages"]) {
      await page.js(`location.hash = "#/${route}"`);
      await page.screen(route);
    }
    await page.js(`location.hash = "#/accueil"`);
    await commands(page);
  } finally {
    await page.close();
  }
}
console.log(failures.length ? `\n${failures.length} échec(s)` : "\nTous les écrans sont bons.");
process.exit(failures.length ? 1 : 0);
