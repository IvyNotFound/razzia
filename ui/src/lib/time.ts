const HOUR = 3_600_000;
const DAY = 24 * HOUR;

const clockFormat = new Intl.DateTimeFormat("fr-FR", { hour: "2-digit", minute: "2-digit" });
const dayFormat = new Intl.DateTimeFormat("fr-FR", { weekday: "short", day: "numeric" });

export const clock = (iso: string): string => clockFormat.format(new Date(iso));

export const dayLabel = (time: number): string => dayFormat.format(time);

export function midnightAfter(time: number): number {
  const date = new Date(time);
  date.setHours(24, 0, 0, 0);
  return date.getTime();
}

/** « 22:00 », « demain 17:00 » ou « mer. 30, 12:00 ». */
export function moment(iso: string, now: number): string {
  const time = Date.parse(iso);
  const midnight = midnightAfter(now);
  if (time < midnight) return clock(iso);
  if (time < midnightAfter(midnight)) return `demain ${clock(iso)}`;
  return `${dayLabel(time)}, ${clock(iso)}`;
}

/** « 45 min », « 22 h » ou « 1 j 17 h ». */
export function duration(ms: number): string {
  if (ms < HOUR) return `${Math.max(1, Math.round(ms / 60_000))}\u00a0min`;
  const hours = Math.floor(ms / HOUR);
  if (ms < DAY) return `${hours}\u00a0h`;
  const rest = hours % 24;
  return `${Math.floor(hours / 24)}\u00a0j` + (rest ? ` ${rest}\u00a0h` : "");
}
