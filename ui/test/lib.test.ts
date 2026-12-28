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

test("times are local", () => {
  expect(clock("2026-12-27T23:48:00Z")).toBe("00:48");
  expect(moment("2026-12-27T21:00:00Z", NOW)).toBe("22:00");
  expect(moment("2026-12-28T16:00:00Z", NOW)).toBe("demain 17:00");
  expect(moment("2026-12-29T23:30:00Z", NOW)).toBe("mer. 30 00:30");
  expect(moment("2027-01-14T11:00:00Z", NOW)).toBe("14 janv., 12:00");
  expect(month("2026-12-31T23:30:00Z")).toBe("Janvier 2027");
});

test("a past moment names its day", () => {
  expect(moment("2026-12-27T17:48:00Z", NOW)).toBe("18:48");
  expect(moment("2026-12-26T17:48:00Z", NOW)).toBe("hier 18:48");
  expect(moment("2026-12-20T17:48:00Z", NOW)).toBe("20 déc., 18:48");
});

test("time left", () => {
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

test("amounts are in cents", () => {
  expect(money({ minor: 5497, currency: "EUR" }).replace(/\s/g, " ")).toBe("54,97 €");
});

test("routing: the four names, or Home", () => {
  for (const name of ["home", "history", "accounts", "settings"]) expect(parseRoute(`#/${name}`)).toBe(name);
  for (const hash of ["", "#", "#/", "#/unknown", "#/accounts/epic", "#constructor"]) expect(parseRoute(hash)).toBe("home");
});

// `Record`: a code added to the contract and forgotten here does not compile.
const ACTIONS: Record<ActionReason, 0> = { session_expired: 0, captcha: 0, two_factor: 0, accept_terms: 0, store_refused: 0, check_possession: 0, marketing_opt_out: 0 };
const FAILURES: Record<FailureReason, 0> = { total_unreadable: 0, total_not_zero: 0, proof_mismatch: 0, not_free_to_keep: 0, unavailable: 0, network: 0, store_changed: 0, internal: 0 };
const ERRORS: Record<ApiError, 0> = { offline: 0, busy: 0, unknown_offer: 0, invalid_settings: 0, closed_by_user: 0, login_refused: 0, store_changed: 0, claim_pending: 0, update_refused: 0, storage: 0, internal: 0 };
const ACCOUNTS: Record<AccountState, 0> = { connected: 0, disconnected: 0, expired: 0, unknown: 0 };
const keys = <K extends string>(record: Record<K, 0>) => Object.keys(record) as K[];

test("each code says what happened and what to do", () => {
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

test("an error outside the contract becomes internal", () => {
  expect(toApiError("busy")).toBe("busy");
  for (const odd of ["toString", "other", new Error("x"), null, { code: "busy" }]) expect(toApiError(odd)).toBe("internal");
});

test("the state fits in one sentence", () => {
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

test("“up to date” only when all is well", () => {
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

test("a game that will not be added is never “up to date”", () => {
  const { snapshot } = structuredClone(FIXTURES.active!);
  snapshot.accounts[1]!.state = "disconnected";
  expect(headline(snapshot, NOW).title).toBe("Un jeu attend une action de votre part");
  snapshot.phase = "paused";
  expect(headline(snapshot, NOW).more).toEqual(["Un jeu attend une action de votre part", "Dernier contrôle\u00a0: 18:48"]);
});

test("before the first check, nothing is “up to date”", () => {
  const { snapshot } = structuredClone(FIXTURES.empty!);
  snapshot.last_check_at = null;
  expect(headline(snapshot, NOW).title).toBe("Premier contrôle à venir");
});

test("no addition is promised when it will not happen", () => {
  const { snapshot } = structuredClone(FIXTURES.active!);
  const offer = snapshot.current.find((o) => o.state === "confirmed")!;
  expect(statusText(offer, snapshot).text).toBe("Ajout au prochain contrôle");
  expect(statusText(offer, { ...snapshot, dry_run: true }).text).toBe("Prêt, pas d’ajout en simulation");
  expect(statusText(offer, { ...snapshot, phase: "paused" }).text).toBe("Ajout après la reprise");
  expect(statusText(offer, { ...snapshot, phase: "offline" }).text).toBe("Ajout au retour d’internet");
  snapshot.settings.modes.gog = "off";
  expect(statusText(offer, snapshot).text).toBe("GOG est désactivé");
});

test("store description: headings, lists and paragraphs, text unchanged", () => {
  expect(readStory("WELCOME TO THE CAFÉ!\nA journey.\nMore.\n\nCONTENTS\n• Puzzles\n• The gardener’s diary\n\n• An ending\n\nThere.\n\n…")).toEqual([
    { kind: "heading", text: "WELCOME TO THE CAFÉ!" },
    { kind: "text", text: "A journey.\nMore." },
    { kind: "heading", text: "CONTENTS" },
    { kind: "list", items: ["Puzzles", "The gardener’s diary", "An ending"] },
    { kind: "text", text: "There." },
    { kind: "text", text: "…" },
  ]);
  // Neither a script without capitals, nor a number, nor a long shouted passage is a heading.
  for (const text of ["これはゲームです", "لعبة جديدة", "2024", "OK", "A".repeat(91)]) expect(readStory(text)).toEqual([{ kind: "text", text }]);
  expect(readStory("- <b>bold</b>")).toEqual([{ kind: "list", items: ["<b>bold</b>"] }]);
});

test("an upcoming offer always names its day, midnight included", () => {
  expect(dayAndTime("2026-12-27T20:00:00Z", NOW)).toBe("aujourd’hui 21:00");
  expect(dayAndTime("2026-12-27T22:59:00Z", NOW)).toBe("aujourd’hui 23:59");
  expect(dayAndTime("2026-12-27T23:00:00Z", NOW)).toBe("demain 00:00");
  // After midnight, the same moment becomes “today”.
  const later = Date.parse("2026-12-27T23:05:00Z");
  expect(dayAndTime("2026-12-28T16:00:00Z", NOW)).toBe("demain 17:00");
  expect(dayAndTime("2026-12-28T16:00:00Z", later)).toBe("aujourd’hui 17:00");
  // Elsewhere, the time alone is enough.
  expect(moment("2026-12-27T20:00:00Z", NOW)).toBe("21:00");
});

test("games and DLC are counted separately", async () => {
  const of = (games: number, dlc: number) => [...Array(games).fill({ kind: "game" }), ...Array(dlc).fill({ kind: "dlc" })] as { kind: "game" | "dlc" }[];
  expect(quantity(of(3, 0)).replace(/\s/g, " ")).toBe("3 jeux");
  expect(quantity(of(0, 3)).replace(/\s/g, " ")).toBe("3 DLC");
  expect(quantity(of(2, 1)).replace(/\s/g, " ")).toBe("2 jeux et 1 DLC");
  await setLanguage("pl");
  expect(quantity(of(5, 2)).replace(/\s/g, " ")).toBe("5 gier i 2 DLC");
  await setLanguage("fr");
});
