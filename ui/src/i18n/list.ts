/** Chaque langue dans sa propre langue, dans l'ordre du menu. */
const LIST = {
  id: { name: "Bahasa Indonesia" },
  cs: { name: "Čeština" },
  da: { name: "Dansk" },
  de: { name: "Deutsch" },
  en: { name: "English" },
  es: { name: "Español" },
  fr: { name: "Français" },
  it: { name: "Italiano" },
  hu: { name: "Magyar" },
  nl: { name: "Nederlands" },
  nb: { name: "Norsk bokmål" },
  pl: { name: "Polski" },
  "pt-BR": { name: "Português (Brasil)" },
  "pt-PT": { name: "Português (Portugal)" },
  ro: { name: "Română" },
  sk: { name: "Slovenčina" },
  fi: { name: "Suomi" },
  sv: { name: "Svenska" },
  vi: { name: "Tiếng Việt" },
  tr: { name: "Türkçe" },
  el: { name: "Ελληνικά" },
  bg: { name: "Български" },
  ru: { name: "Русский" },
  uk: { name: "Українська" },
  he: { name: "עברית", rtl: true },
  ar: { name: "العربية", rtl: true },
  hi: { name: "हिन्दी" },
  th: { name: "ไทย" },
  ko: { name: "한국어" },
  ja: { name: "日本語" },
  "zh-Hans": { name: "简体中文" },
  "zh-Hant": { name: "繁體中文" },
} as const satisfies Record<string, { name: string; rtl?: true }>;

export type Language = keyof typeof LIST;
export const LANGUAGES: Record<Language, { name: string; rtl?: true }> = LIST;

const isLanguage = (tag: string): tag is Language => Object.hasOwn(LANGUAGES, tag);

/** La langue la plus proche d'une étiquette BCP 47, sinon l'anglais. */
export function matchLanguage(tag: string): Language {
  let known: Intl.Locale;
  try {
    known = new Intl.Locale(tag);
  } catch {
    return "en";
  }
  const { language, region } = known;
  if (language === "zh") return known.maximize().script === "Hant" ? "zh-Hant" : "zh-Hans";
  // Seul le Brésil écrit à la brésilienne ; « pt » seul désigne le Brésil.
  if (language === "pt") return region && region !== "BR" ? "pt-PT" : "pt-BR";
  if (language === "no" || language === "nn") return "nb";
  return isLanguage(language) ? language : "en";
}
