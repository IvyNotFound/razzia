import { shallowRef } from "vue";
import { LANGUAGES, matchLanguage, type Language } from "./list";
import type { Key, Messages, PluralForms, PluralKey, Variables } from "./types";

const files = import.meta.glob<Messages>("./languages/*.ts", { import: "default" });

const current = shallowRef<{ language: Language; locale: string; messages: Messages; plural: Intl.PluralRules } | null>(null);
let wanted = 0;

/** Loads and shows a language. `null`: the Windows one. */
export async function setLanguage(tag: string | null): Promise<void> {
  const turn = ++wanted;
  const language = matchLanguage(tag ?? navigator.language);
  if (current.value?.language === language) return;
  const messages = await files[`./languages/${language}.ts`]!();
  if (turn !== wanted) return;
  // The Windows region refines dates and amounts: UK English is not US English.
  const locale = matchLanguage(navigator.language) === language ? navigator.language : language;
  // `latn`: the same digits everywhere, as on the store pages.
  current.value = { language, locale: new Intl.Locale(locale, { numberingSystem: "latn" }).toString(), messages, plural: new Intl.PluralRules(language) };
  Object.assign(document.documentElement, { lang: language, dir: LANGUAGES[language].rtl ? "rtl" : "ltr" });
}

function active() {
  if (!current.value) throw new Error("no language loaded");
  return current.value;
}

export const language = (): Language => active().language;
/** A language's name, in the interface language. */
export const languageName = (tag: string): string => new Intl.DisplayNames(locale(), { type: "language" }).of(tag) ?? tag;

/** Tag for `Intl`: changes with the language, even inside a `computed`. */
export const locale = (): string => active().locale;

/** Keeps one `Intl` formatter per language. */
export function perLocale<T>(make: (locale: string) => T): () => T {
  let last: { locale: string; format: T } | undefined;
  return () => {
    if (last?.locale !== locale()) last = { locale: locale(), format: make(locale()) };
    return last.format;
  };
}
const numbers = perLocale((tag) => new Intl.NumberFormat(tag));

/** The small word before a name changes before a vowel: “d’Epic”, “de GOG”. */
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
    // A Latin name keeps its reading direction inside Arabic or Hebrew text.
    return LANGUAGES[language].rtl ? `\u2068${value}\u2069` : String(value);
  });
  const rule = BEFORE_VOWEL[language];
  return rule && ("store" in given || "game" in given) ? filled.replace(...rule) : filled;
}
