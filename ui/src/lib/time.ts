import { perLocale, t } from "../i18n";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;

const dates = (options: Intl.DateTimeFormatOptions) => perLocale((tag) => new Intl.DateTimeFormat(tag, options));
const TIME = { hour: "2-digit", minute: "2-digit" } as const;
const clockFormat = dates(TIME);
const dayFormat = dates({ weekday: "short", day: "numeric", ...TIME });
const farFormat = dates({ day: "numeric", month: "short", ...TIME });
const dateFormat = dates({ day: "numeric", month: "long" });
const longFormat = dates({ day: "numeric", month: "long", year: "numeric" });
const monthFormat = dates({ month: "long", year: "numeric" });
const nearFormat = perLocale((tag) => new Intl.RelativeTimeFormat(tag, { numeric: "auto" }));
const unit = (name: "minute" | "hour" | "day") =>
  perLocale((tag) => new Intl.NumberFormat(tag, { style: "unit", unit: name, unitDisplay: "short" }));
const minuteFormat = unit("minute");
const hourFormat = unit("hour");
const dayCount = unit("day");
const together = perLocale((tag) => new Intl.ListFormat(tag, { type: "unit", style: "narrow" }));

/** Heure locale : « 18:00 ». */
export const clock = (iso: string): string => clockFormat().format(new Date(iso));
/** Date locale : « 27 décembre ». */
export const date = (iso: string): string => dateFormat().format(new Date(iso));
/** Avec l'année : « 27 décembre 2026 ». */
export const fullDate = (iso: string): string => longFormat().format(new Date(iso));
/** Un jour sans heure, `AAAA-MM-JJ`, le même partout. `null` s'il est illisible. */
export function dayOnly(day: string): string | null {
  const [y, m, d] = day.split("-").map(Number);
  return y && m && d ? longFormat().format(new Date(y, m - 1, d)) : null;
}
/** Mois local : « Décembre 2026 ». */
export function month(iso: string): string {
  const text = monthFormat().format(new Date(iso));
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function midnightAfter(time: number): number {
  const day = new Date(time);
  day.setHours(24, 0, 0, 0);
  return day.getTime();
}

/** « 22:00 », « hier 18:48 », « demain 17:00 », « mer. 30 12:00 », puis « 14 janv., 12:00 » au-delà d'une semaine. */
export function moment(iso: string, now: number): string {
  const time = Date.parse(iso);
  // Arrondi : un changement d'heure donne un jour de 23 ou 25 heures.
  const days = Math.round((midnightAfter(time) - midnightAfter(now)) / DAY);
  if (days === 0) return clock(iso);
  if (Math.abs(days) === 1) return `${nearFormat().format(days, "day")} ${clock(iso)}`;
  return (days > 0 && time - now < 6 * DAY ? dayFormat : farFormat)().format(time);
}

/** Comme `moment`, mais nomme aussi le jour même : « aujourd'hui 17:00 ». Pour une date que rien d'autre ne situe. */
export const dayAndTime = (iso: string, now: number): string =>
  midnightAfter(Date.parse(iso)) === midnightAfter(now) ? `${nearFormat().format(0, "day")} ${clock(iso)}` : moment(iso, now);

/** « 45 min », « 22 h », « 1 j 17 h », puis « 12 j » au-delà d'une semaine. */
function duration(ms: number): string {
  if (ms < HOUR) return minuteFormat().format(Math.max(1, Math.floor(ms / 60_000)));
  const hours = Math.floor(ms / HOUR);
  if (ms < DAY) return hourFormat().format(hours);
  const days = Math.floor(hours / 24);
  const rest = days < 7 ? hours % 24 : 0;
  return rest ? together().format([dayCount().format(days), hourFormat().format(rest)]) : dayCount().format(days);
}

/** Temps restant, ou `null` si la fin est inconnue. */
export function remaining(iso: string | null, now: number): string | null {
  if (iso === null) return null;
  const ms = Date.parse(iso) - now;
  return ms > 0 ? duration(ms) : t("time.ended");
}
