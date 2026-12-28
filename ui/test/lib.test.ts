import { beforeAll, expect, test } from "vitest";
import { toApiError } from "../src/api";
import type { AccountState, ActionReason, ApiError, FailureReason, StoreId } from "../src/contract/contract";
import { FIXTURES } from "../src/dev/fake";
import { quantity, accountText, actionText, apiErrorText, failureText, headline, money, statusText } from "../src/lib/text";
import { setLanguage } from "../src/i18n";
import { readStory } from "../src/lib/story";
import { clock, dayAndTime, moment, month, remaining } from "../src/lib/time";
import { parseRoute } from "../src/router";

beforeAll(() => setLanguage("fr"));

const NOW = Date.parse("2026-12-27T18:00:00Z");

test("les heures sont locales", () => {
  expect(clock("2026-12-27T23:48:00Z")).toBe("00:48");
  expect(moment("2026-12-27T21:00:00Z", NOW)).toBe("22:00");
  expect(moment("2026-12-28T16:00:00Z", NOW)).toBe("demain 17:00");
  expect(moment("2026-12-29T23:30:00Z", NOW)).toBe("mer. 30 00:30");
  expect(moment("2027-01-14T11:00:00Z", NOW)).toBe("14 janv., 12:00");
  expect(month("2026-12-31T23:30:00Z")).toBe("Janvier 2027");
});

test("un moment passé dit son jour", () => {
  expect(moment("2026-12-27T17:48:00Z", NOW)).toBe("18:48");
  expect(moment("2026-12-26T17:48:00Z", NOW)).toBe("hier 18:48");
  expect(moment("2026-12-20T17:48:00Z", NOW)).toBe("20 déc., 18:48");
});

test("temps restant", () => {
  const left = (iso: string | null) => remaining(iso, NOW)?.replace(/\s/g, " ");
  expect(left("2026-12-27T18:00:20Z")).toBe("1 min");
  expect(left("2026-12-27T18:59:59Z")).toBe("59 min");
  expect(left("2026-12-28T16:00:00Z")).toBe("22 h");
  expect(left("2026-12-28T18:00:00Z")).toBe("1 j");
  expect(left("2026-12-29T11:00:00Z")).toBe("1 j 17 h");
  expect(left("2027-01-08T20:00:00Z")).toBe("12 j");
  expect(left("2026-12-27T18:00:00Z")).toBe("terminée");
  expect(left(null)).toBeUndefined();
});

test("les montants sont des centimes", () => {
  expect(money({ minor: 5497, currency: "EUR" }).replace(/\s/g, " ")).toBe("54,97 €");
});

test("routage : les quatre noms, sinon l'accueil", () => {
  for (const name of ["accueil", "historique", "comptes", "reglages"]) expect(parseRoute(`#/${name}`)).toBe(name);
  for (const hash of ["", "#", "#/", "#/inconnu", "#/comptes/epic", "#constructor"]) expect(parseRoute(hash)).toBe("accueil");
});

// `Record` : un code ajouté au contrat et oublié ici ne compile pas.
const ACTIONS: Record<ActionReason, 0> = { session_expired: 0, captcha: 0, two_factor: 0, accept_terms: 0, store_refused: 0, check_possession: 0, marketing_opt_out: 0 };
const FAILURES: Record<FailureReason, 0> = { total_unreadable: 0, total_not_zero: 0, proof_mismatch: 0, not_free_to_keep: 0, unavailable: 0, network: 0, store_changed: 0, internal: 0 };
const ERRORS: Record<ApiError, 0> = { offline: 0, busy: 0, unknown_offer: 0, invalid_settings: 0, closed_by_user: 0, login_refused: 0, store_changed: 0, claim_pending: 0, update_refused: 0, storage: 0, internal: 0 };
const ACCOUNTS: Record<AccountState, 0> = { connected: 0, disconnected: 0, expired: 0, unknown: 0 };
const keys = <K extends string>(record: Record<K, 0>) => Object.keys(record) as K[];

test("chaque code dit ce qui s'est passé et quoi faire", () => {
  for (const store of ["epic", "gog", "steam"] satisfies StoreId[]) {
    for (const texts of [
      keys(ACTIONS).map((r) => actionText(r, store, "auto")),
      keys(FAILURES).map((r) => failureText(r, store)),
      keys(ERRORS).map((e) => apiErrorText(e)),
    ]) {
      for (const { what, todo } of texts) {
        expect(what).toMatch(/^\S.{8,}[^.]$/);
        expect(todo).toMatch(/^\S.{8,}\.$/);
        expect(what + todo).not.toMatch(/undefined|_/);
      }
      expect(new Set(texts.map((t) => t.what)).size).toBe(texts.length);
    }
    expect(new Set(keys(ACCOUNTS).map((s) => accountText(s, store, "auto").what)).size).toBe(4);
  }
});

test("une erreur hors contrat devient interne", () => {
  expect(toApiError("busy")).toBe("busy");
  for (const odd of ["toString", "autre", new Error("x"), null, { code: "busy" }]) expect(toApiError(odd)).toBe("internal");
});

test("l'état tient en une phrase", () => {
  const title = (name: string) => headline(FIXTURES[name]!.snapshot, NOW).title;
  expect(title("active")).toBe("Tout est à jour");
  expect(headline(FIXTURES.active!.snapshot, NOW).detail).toBe("Prochain contrôle\u00a0: demain 00:48");
  expect(title("action_required")).toBe("7 jeux attendent une action de votre part");
  expect(title("failures")).toBe("5 jeux n’ont pas été ajoutés");
  expect(title("checking")).toBe("Contrôle en cours");
  expect(headline(FIXTURES.claiming!.snapshot, NOW)).toEqual({ title: "Ajout en cours", detail: "Memento Quest, sur GOG", more: [] });
  expect(title("paused")).toBe("En pause");
  expect(title("offline")).toBe("Hors ligne");
});

test("« à jour » seulement quand tout va bien", () => {
  const { snapshot } = structuredClone(FIXTURES.empty!);
  const title = () => headline(snapshot, NOW).title;
  snapshot.failing_stores = ["gog"];
  expect(title()).toBe("Dernier contrôle incomplet");
  snapshot.accounts[2]!.state = "expired";
  expect(title()).toBe("Dernier contrôle incomplet");
  snapshot.accounts[0]!.state = "expired";
  expect(title()).toBe("Epic est à reconnecter");
  snapshot.settings.modes.epic = "off";
  expect(title()).toBe("Dernier contrôle incomplet");
  for (const account of snapshot.accounts) account.state = "disconnected";
  expect(title()).toBe("Aucune boutique connectée");
});

test("un jeu qui ne sera pas ajouté n'est jamais « à jour »", () => {
  const { snapshot } = structuredClone(FIXTURES.active!);
  snapshot.accounts[1]!.state = "disconnected";
  expect(headline(snapshot, NOW).title).toBe("Un jeu attend une action de votre part");
  snapshot.phase = "paused";
  expect(headline(snapshot, NOW).more).toEqual(["Un jeu attend une action de votre part", "Dernier contrôle\u00a0: 18:48"]);
});

test("avant le premier contrôle, rien n'est « à jour »", () => {
  const { snapshot } = structuredClone(FIXTURES.empty!);
  snapshot.last_check_at = null;
  expect(headline(snapshot, NOW).title).toBe("Premier contrôle à venir");
});

test("aucun ajout promis quand il n'aura pas lieu", () => {
  const { snapshot } = structuredClone(FIXTURES.active!);
  const offer = snapshot.current.find((o) => o.state === "confirmed")!;
  expect(statusText(offer, snapshot).text).toBe("Ajout au prochain contrôle");
  expect(statusText(offer, { ...snapshot, dry_run: true }).text).toBe("Prêt, pas d’ajout en simulation");
  expect(statusText(offer, { ...snapshot, phase: "paused" }).text).toBe("Ajout après la reprise");
  expect(statusText(offer, { ...snapshot, phase: "offline" }).text).toBe("Ajout au retour d’internet");
  snapshot.settings.modes.gog = "off";
  expect(statusText(offer, snapshot).text).toBe("GOG est désactivé");
});

test("description de boutique : intertitres, listes et paragraphes, texte inchangé", () => {
  expect(readStory("EMBARQUEZ À 2 !\nUn voyage.\nSuite.\n\nCONTENU\n• Des énigmes\n• De l’eau\n\n• Une fin\n\nVoilà.\n\n…")).toEqual([
    { kind: "heading", text: "EMBARQUEZ À 2 !" },
    { kind: "text", text: "Un voyage.\nSuite." },
    { kind: "heading", text: "CONTENU" },
    { kind: "list", items: ["Des énigmes", "De l’eau", "Une fin"] },
    { kind: "text", text: "Voilà." },
    { kind: "text", text: "…" },
  ]);
  // Ni une écriture sans majuscules, ni un nombre, ni un long passage crié ne sont des intertitres.
  for (const text of ["これはゲームです", "لعبة جديدة", "2024", "OK", "A".repeat(91)]) expect(readStory(text)).toEqual([{ kind: "text", text }]);
  expect(readStory("- <b>gras</b>")).toEqual([{ kind: "list", items: ["<b>gras</b>"] }]);
});

test("une offre à venir nomme toujours son jour, minuit compris", () => {
  expect(dayAndTime("2026-12-27T20:00:00Z", NOW)).toBe("aujourd’hui 21:00");
  expect(dayAndTime("2026-12-27T22:59:00Z", NOW)).toBe("aujourd’hui 23:59");
  expect(dayAndTime("2026-12-27T23:00:00Z", NOW)).toBe("demain 00:00");
  // Après minuit, le même moment devient « aujourd'hui ».
  const later = Date.parse("2026-12-27T23:05:00Z");
  expect(dayAndTime("2026-12-28T16:00:00Z", NOW)).toBe("demain 17:00");
  expect(dayAndTime("2026-12-28T16:00:00Z", later)).toBe("aujourd’hui 17:00");
  // Ailleurs, l'heure seule suffit.
  expect(moment("2026-12-27T20:00:00Z", NOW)).toBe("21:00");
});

test("jeux et DLC se comptent à part", async () => {
  const of = (games: number, dlc: number) => [...Array(games).fill({ kind: "game" }), ...Array(dlc).fill({ kind: "dlc" })] as { kind: "game" | "dlc" }[];
  expect(quantity(of(3, 0)).replace(/\s/g, " ")).toBe("3 jeux");
  expect(quantity(of(0, 3)).replace(/\s/g, " ")).toBe("3 DLC");
  expect(quantity(of(2, 1)).replace(/\s/g, " ")).toBe("2 jeux et 1 DLC");
  await setLanguage("pl");
  expect(quantity(of(5, 2)).replace(/\s/g, " ")).toBe("5 gier i 2 DLC");
  await setLanguage("fr");
});
