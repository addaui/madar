import type { Key } from "../../i18n/i18n";

/** When a schedule is due, as `schedule.save` takes it. Monday is 1. */
export type When = { kind: "minutes"; minutes: number } | { kind: "day"; at: string } | { kind: "week"; at: string; days: number[] } | { kind: "month"; at: string; day: number };

type T = (key: Key, vars?: Record<string, string | number>) => string;

/** 5 January 1970 was a Monday. */
export const dayName = (n: number, lang: string, style: "long" | "short" = "long") => new Intl.DateTimeFormat(lang, { weekday: style, timeZone: "UTC" }).format(new Date(Date.UTC(1970, 0, 4 + n)));
export const clock = (at: string, lang: string) => new Intl.DateTimeFormat(lang, { timeStyle: "short", timeZone: "UTC" }).format(new Date(`1970-01-01T${at}:00Z`));

/** "Every 3 days", for whole days from two on; else nothing, and it is said in minutes or hours. */
export const inDays = (minutes: number, t: T, lang: string) => minutes >= 2880 && minutes % 1440 === 0
  ? t("everySpan", { span: new Intl.NumberFormat(lang, { style: "unit", unit: "day", unitDisplay: "long" }).format(minutes / 1440) }) : null;

/** "Every Monday at 9:00 AM". */
export function say(w: When, t: T, lang: string): string {
  if (w.kind === "minutes") return inDays(w.minutes, t, lang) ?? t("everyMinutes", { n: w.minutes });
  const at = clock(w.at, lang);
  if (w.kind === "day" || (w.kind === "week" && w.days.length === 7)) return t("everyDayAt", { at });
  if (w.kind === "month") return t("everyMonthAt", { day: w.day, at });
  return t("everyWeekAt", { days: new Intl.ListFormat(lang).format([...w.days].sort().map((d) => dayName(d, lang))), at });
}

/** The next time by the clock of this device: shown while a schedule is written. What is saved is reckoned by the server. */
export function nextHere(w: When, now = new Date()): Date | null {
  if (w.kind === "minutes") return w.minutes >= 5 ? new Date(now.getTime() + w.minutes * 60_000) : null;
  const [h, m] = w.at.split(":").map(Number);
  if (h === undefined || m === undefined || Number.isNaN(h + m)) return null;
  for (let i = 0; i < 63; i++) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + i, h, m);
    const last = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
    const fits = w.kind === "day" || (w.kind === "week" ? w.days.includes(d.getDay() || 7) : d.getDate() === Math.min(w.day, last));
    if (fits && d > now) return d;
  }
  return null;
}
