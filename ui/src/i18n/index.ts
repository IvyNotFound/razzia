import { shallowRef } from "vue";
import { LANGUAGES, matchLanguage, type Language } from "./list";
import type { Key, Messages, PluralForms, PluralKey, Variables } from "./types";

const files = import.meta.glob<Messages>("./languages/*.ts", { import: "default" });

const current = shallowRef<{ language: Language; locale: string; messages: Messages; plural: Intl.PluralRules } | null>(null);
let wanted = 0;

/** Charge et affiche une langue. `null` : celle de Windows. */
export async function setLanguage(tag: string | null): Promise<void> {
  const turn = ++wanted;
  const language = matchLanguage(tag ?? navigator.language);
  if (current.value?.language === language) return;
  const messages = await files[`./languages/${language}.ts`]!();
  if (turn !== wanted) return;
  // Le pays de Windows précise dates et montants : l'anglais du Royaume-Uni n'est pas celui des États-Unis.
  const locale = matchLanguage(navigator.language) === language ? navigator.language : language;
  // `latn` : mêmes chiffres partout, comme sur les pages des boutiques.
  current.value = { language, locale: new Intl.Locale(locale, { numberingSystem: "latn" }).toString(), messages, plural: new Intl.PluralRules(language) };
  Object.assign(document.documentElement, { lang: language, dir: LANGUAGES[language].rtl ? "rtl" : "ltr" });
}

function active() {
  if (!current.value) throw new Error("aucune langue chargée");
  return current.value;
}

export const language = (): Language => active().language;
/** Le nom d'une langue, dans celle de l'interface. */
export const languageName = (tag: string): string => new Intl.DisplayNames(locale(), { type: "language" }).of(tag) ?? tag;

/** Étiquette pour `Intl` : change avec la langue, y compris dans un `computed`. */
export const locale = (): string => active().locale;

/** Garde un formateur `Intl` par langue. */
export function perLocale<T>(make: (locale: string) => T): () => T {
  let last: { locale: string; format: T } | undefined;
  return () => {
    if (last?.locale !== locale()) last = { locale: locale(), format: make(locale()) };
    return last.format;
  };
}
const numbers = perLocale((tag) => new Intl.NumberFormat(tag));

/** Le petit mot placé avant un nom change devant une voyelle : « d'Epic », « de GOG ». */
const BEFORE_VOWEL: Partial<Record<Language, [RegExp, string]>> = {
  fr: [/(^|\s)de (?=[AEIOU])/g, "$1d’"],
  hu: [/(^|\s)([Aa]) (?=[AEIOU])/g, "$1$2z "],
};

type Values<K extends Key> = Record<Variables<K>, string | number> & (K extends PluralKey ? { n: number } : unknown);
type Arguments<K extends Key> = [K] extends [PluralKey] ? [values: Values<K>] : [Variables<K>] extends [never] ? [] : [values: Values<K>];

export function t<K extends Key>(key: K, ...[values]: Arguments<K>): string {
  const { language, messages, plural } = active();
  const entry: string | PluralForms = messages[key];
  const given = (values ?? {}) as Record<string, string | number>;
  const text = typeof entry === "string" ? entry : (entry[plural.select(Number(given.n))] ?? entry.other);
  const filled = text.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = given[name];
    if (typeof value === "number") return numbers().format(value);
    // Un nom latin garde son sens de lecture au milieu d'un texte arabe ou hébreu.
    return LANGUAGES[language].rtl ? `\u2068${value}\u2069` : String(value);
  });
  const rule = BEFORE_VOWEL[language];
  return rule && ("store" in given || "game" in given) ? filled.replace(...rule) : filled;
}
