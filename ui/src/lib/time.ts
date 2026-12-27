const HOUR = 3_600_000;
const DAY = 24 * HOUR;

const clockFormat = new Intl.DateTimeFormat("fr-FR", { hour: "2-digit", minute: "2-digit" });
const dayFormat = new Intl.DateTimeFormat("fr-FR", { weekday: "short", day: "numeric" });
const farFormat = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short" });
const dateFormat = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "long" });
const monthFormat = new Intl.DateTimeFormat("fr-FR", { month: "long", year: "numeric" });

/** Heure locale : « 18:00 ». */
export const clock = (iso: string): string => clockFormat.format(new Date(iso));
/** Date locale : « 27 décembre ». */
export const date = (iso: string): string => dateFormat.format(new Date(iso));
/** Mois local : « Décembre 2026 ». */
export function month(iso: string): string {
  const text = monthFormat.format(new Date(iso));
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** Un moment passé : « à 18:48 », « hier à 18:48 », « le 20 décembre à 18:48 ». */
export function past(iso: string, now: number): string {
  const end = midnightAfter(Date.parse(iso));
  if (end > now) return `à ${clock(iso)}`;
  return midnightAfter(end) > now ? `hier à ${clock(iso)}` : `le ${date(iso)} à ${clock(iso)}`;
}

export const isToday = (iso: string, now: number): boolean => midnightAfter(Date.parse(iso)) === midnightAfter(now);

function midnightAfter(time: number): number {
  const day = new Date(time);
  day.setHours(24, 0, 0, 0);
  return day.getTime();
}

/** « 22:00 », « demain 17:00 », « mer. 30, 12:00 », puis « 14 janv., 12:00 » au-delà d'une semaine. */
export function moment(iso: string, now: number): string {
  const time = Date.parse(iso);
  const midnight = midnightAfter(now);
  if (time < midnight) return clock(iso);
  if (time < midnightAfter(midnight)) return `demain ${clock(iso)}`;
  return `${(time - now < 6 * DAY ? dayFormat : farFormat).format(time)}, ${clock(iso)}`;
}

/** « 45 min », « 22 h », « 1 j 17 h », puis « 12 j » au-delà d'une semaine. */
function duration(ms: number): string {
  if (ms < HOUR) return `${Math.max(1, Math.floor(ms / 60_000))}\u00a0min`;
  const hours = Math.floor(ms / HOUR);
  if (ms < DAY) return `${hours}\u00a0h`;
  const days = Math.floor(hours / 24);
  const rest = days < 7 ? hours % 24 : 0;
  return `${days}\u00a0j${rest ? ` ${rest}\u00a0h` : ""}`;
}

/** Temps restant, ou `null` si la fin est inconnue. */
export function remaining(iso: string | null, now: number): string | null {
  if (iso === null) return null;
  const ms = Date.parse(iso) - now;
  return ms > 0 ? duration(ms) : "terminée";
}
