// Dates and names in words. Days are local: "2027-01-08" is never turned into a moment in another time zone.
import type { Item, Kind } from "./bridge";

export const NAMES: Record<Kind, string> = {
  task: "Task",
  note: "Note",
  journal: "Journal",
  reminder: "Reminder",
  question: "Question",
  action: "Action",
};

const at = (day: string, time = "12:00") => new Date(`${day.slice(0, 10)}T${time.slice(0, 5)}`);
const two = (n: number) => String(n).padStart(2, "0");
export const dayOf = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
export const timeOf = (d: Date) => `${two(d.getHours())}:${two(d.getMinutes())}`;

export function addDays(day: string, n: number): string {
  const d = at(day);
  d.setDate(d.getDate() + n);
  return dayOf(d);
}

const show = (day: string, how: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat("en-GB", how).format(at(day));
export const longDay = (day: string) => show(day, { weekday: "long", day: "numeric", month: "long" });

export function shortDay(day: string, today: string): string {
  if (day === today) return "Today";
  if (day === addDays(today, 1)) return "Tomorrow";
  if (day === addDays(today, -1)) return "Yesterday";
  if (day > today && day < addDays(today, 7)) return show(day, { weekday: "short" });
  const year = day.slice(0, 4) === today.slice(0, 4) ? {} : ({ year: "numeric" } as const);
  return show(day, { day: "numeric", month: "short", ...year });
}

export function due(item: Pick<Item, "date" | "time">, today: string): string | null {
  if (!item.date) return null;
  return shortDay(item.date, today) + (item.time ? `, ${item.time.slice(0, 5)}` : "");
}

export function isLate(item: Item, now: string): boolean {
  if (!item.date || item.done) return false;
  return item.time ? `${item.date}T${item.time}` < now : item.date < now.slice(0, 10);
}

/** For the three quick choices of a reminder. */
export function soon(now: Date): { name: string; date: string; time: string }[] {
  const hour = new Date(now.getTime() + 3_600_000);
  const today = dayOf(now);
  const tonight = now.getHours() < 20;
  return [
    { name: "In 1 hour", date: dayOf(hour), time: timeOf(hour) },
    tonight ? { name: "Tonight, 20:00", date: today, time: "20:00" } : { name: "Tomorrow, 20:00", date: addDays(today, 1), time: "20:00" },
    { name: "Tomorrow, 09:00", date: addDays(today, 1), time: "09:00" },
  ];
}

export type Block = { title: string; lines: string[] };

/** A standup is written as **Title** and lines that begin with a dash. */
export function blocks(standup: string): Block[] {
  const out: Block[] = [];
  for (const line of standup.split("\n")) {
    const title = /^\*\*(.+)\*\*$/.exec(line.trim())?.[1];
    if (title) out.push({ title, lines: [] });
    else if (line.trim()) {
      if (out.length === 0) out.push({ title: "", lines: [] });
      out.at(-1)?.lines.push(line.trim().replace(/^- /, ""));
    }
  }
  return out;
}
