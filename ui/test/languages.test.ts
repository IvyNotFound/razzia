import { beforeAll, describe, expect, test } from "vitest";
import { createApp, nextTick } from "vue";
import App from "../src/App.vue";
import { fakeApi } from "../src/dev/fake";
import { setLanguage, t } from "../src/i18n";
import french from "../src/i18n/languages/fr";
import { LANGUAGES, matchLanguage, type Language } from "../src/i18n/list";
import type { Messages } from "../src/i18n/types";
import { money } from "../src/lib/text";
import { moment, remaining } from "../src/lib/time";
import { ROUTES } from "../src/router";
import { connect } from "../src/store";

const files = import.meta.glob<Messages>("../src/i18n/languages/*.ts", { eager: true, import: "default" });
const TAGS = Object.keys(LANGUAGES) as Language[];
const KEYS = Object.keys(french) as (keyof Messages)[];
const formsOf = (entry: Messages[keyof Messages]): string[] => (typeof entry === "string" ? [entry] : Object.values(entry));

test("un fichier par langue du menu, et inversement", () => {
  expect(Object.keys(files).map((path) => path.replace(/^.*\/|\.ts$/g, "")).sort()).toEqual([...TAGS].sort());
});

describe.each(TAGS)("%s", (tag) => {
  const messages = files[`../src/i18n/languages/${tag}.ts`]!;

  test("textes propres", () => {
    for (const key of KEYS)
      for (const text of formsOf(messages[key])) {
        expect(text, key).toBe(text.trim());
        expect(text, key).not.toBe("");
        expect(text, key).not.toMatch(/—|\s\s|[\u200e\u200f\u202a-\u202e\u2066-\u2069]|razzia/);
        if (key.endsWith(".what")) expect(text, key).not.toMatch(/[.。।]$/);
        else if (key.endsWith(".todo") && tag !== "th" && key !== "tour.ready.missing") expect(text, key).toMatch(/[.。।!！]$/);
      }
  });

  test("toutes les formes du pluriel", () => {
    const rules = new Intl.PluralRules(tag);
    const used = new Map<Intl.LDMLPluralRule, number[]>();
    for (let n = 1; n <= 200; n++) used.set(rules.select(n), [...(used.get(rules.select(n)) ?? []), n]);
    for (const key of KEYS) {
      const entry = messages[key];
      if (typeof entry === "string") continue;
      expect(Object.keys(entry), key).toEqual(expect.arrayContaining([...used.keys()]));
      if (!entry.other.includes("{n}")) continue;
      // Une forme sans son nombre ne peut servir que pour un seul nombre.
      for (const [rule, numbers] of used) if (!entry[rule]!.includes("{n}")) expect(numbers, `${key} ${rule}`).toHaveLength(1);
    }
  });

  test("chaque écran s'affiche", async () => {
    await setLanguage(tag);
    for (const [scenario, screens] of [["action_required", ROUTES.map((r) => r.name)], ["failures", ["accueil"]], ["active", ["jeu/gog:memento-quest"]], ["onboarding", ["accueil"]]] as const)
      for (const name of screens) {
        document.body.innerHTML = "";
        const app = createApp(App);
        app.mount(document.body.appendChild(document.createElement("div")));
        const stop = connect(fakeApi(scenario, { language: tag }));
        location.hash = `#/${name}`;
        dispatchEvent(new Event("hashchange"));
        await new Promise((done) => setTimeout(done, 5));
        await nextTick();
        expect(document.querySelectorAll('main:not([style*="none"]) h1')).toHaveLength(1);
        expect(document.body.textContent).not.toMatch(/\b(undefined|null|NaN)\b|\{\w+\}/);
        // Le nom affiché prend sa majuscule, libellés accessibles compris ; les adresses gardent la leur.
        const labels = [...document.querySelectorAll("[aria-label], [title], [alt], [placeholder]")].flatMap((e) => ["aria-label", "title", "alt", "placeholder"].map((name) => e.getAttribute(name) ?? ""));
        expect([document.body.textContent, ...labels].join("\n").replace(/https?:\/\/\S+/g, "")).not.toContain("razzia");
        stop();
        app.unmount();
      }
  });
});

test("étiquette de Windows vers une langue prévue, sinon l'anglais", () => {
  const expected: Record<string, Language> = {
    "fr-CA": "fr", "en-GB": "en", "de-AT": "de", "pt-BR": "pt-BR", pt: "pt-BR", "pt-PT": "pt-PT", "pt-AO": "pt-PT", "nb-NO": "nb", "nn-NO": "nb", no: "nb",
    "zh-CN": "zh-Hans", "zh-SG": "zh-Hans", zh: "zh-Hans", "zh-TW": "zh-Hant", "zh-HK": "zh-Hant", "zh-Hant": "zh-Hant", iw: "he", in: "id",
    "ca-ES": "en", eo: "en", "": "en", "pas une étiquette": "en",
  };
  for (const [tag, language] of Object.entries(expected)) expect(matchLanguage(tag), tag).toBe(language);
});

describe("formes propres à une langue", () => {
  const NOW = Date.parse("2026-12-27T18:00:00Z");
  beforeAll(() => setLanguage("fr"));

  test("petit mot devant une voyelle", async () => {
    await setLanguage("fr");
    expect(t("failure.store_changed.what", { store: "Epic" })).toBe("La page d’Epic a changé");
    expect(t("failure.store_changed.what", { store: "GOG" })).toBe("La page de GOG a changé");
  });

  test("dates, durées, montants et pluriels suivent la langue", async () => {
    await setLanguage("ru");
    expect([1, 3, 5, 21].map((n) => new Intl.PluralRules("ru").select(n))).toEqual(["one", "few", "many", "one"]);
    expect(moment("2026-12-28T16:00:00Z", NOW)).toBe("завтра 17:00");
    await setLanguage("ar");
    expect(money({ minor: 5497, currency: "EUR" })).toContain("54");
    expect(remaining("2026-12-29T11:00:00Z", NOW)).toMatch(/17/);
    expect(t("button.open", { store: "Epic" })).toContain("\u2068Epic\u2069");
  });
});
