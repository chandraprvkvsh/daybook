import { type Board, api } from "../bridge";
import { useLoad } from "../hooks";
import { Needy, Rows, Section, Unsorted } from "../Rows";
import type { ListProps } from "../App";
import { isLate, longDay } from "../words";

export function sort(b: Board) {
  const today = b.now.slice(0, 10);
  const needs = b.open.filter((i) => i.need === "time" || i.need === "confirm").concat(b.check.filter((i) => i.need === "check"));
  const asked = new Set(needs.map((i) => i.id));
  const rest = b.open.filter((i) => !asked.has(i.id));
  const byTime = (a: { date: string | null; time: string | null }, c: typeof a) =>
    `${a.date ?? "9"}${a.time ?? "9"}`.localeCompare(`${c.date ?? "9"}${c.time ?? "9"}`);
  const late = rest.filter((i) => isLate(i, b.now)).sort(byTime);
  const lateIds = new Set(late.map((i) => i.id));
  const ahead = rest.filter((i) => !lateIds.has(i.id));
  return {
    needs,
    late,
    due: ahead.filter((i) => i.kind === "task" && i.date === today).sort(byTime),
    reminders: ahead.filter((i) => i.kind === "reminder").sort(byTime).slice(0, 5),
  };
}

export function Today({ open, openId }: ListProps) {
  const { data: b, fail } = useLoad("board", api.board);
  if (!b) return fail ? <p className="error">{fail}</p> : null;
  const { needs, late, due, reminders } = sort(b);
  const props = { now: b.now, open, openId };
  const wants = needs.length + b.unsorted.length;
  const summary = [
    due.length + late.length > 0 ? `${due.length + late.length} due` : "Nothing due",
    `${b.doneToday} done today`,
    wants > 0 ? `${wants} to look at` : null,
  ];
  return (
    <>
      <header className="page-head">
        <h1>{longDay(b.now)}</h1>
        <p className="hint">{summary.filter(Boolean).join(" · ")}</p>
      </header>
      {wants > 0 && (
        <Section title="Needs you" count={wants}>
          <ul className="cards">
            {b.unsorted.map((u) => (
              <Unsorted key={`u${u.id}`} u={u} />
            ))}
            {needs.map((i) => (
              <Needy key={i.id} item={i} now={b.now} open={open} />
            ))}
          </ul>
        </Section>
      )}
      {late.length > 0 && (
        <Section title="Late" count={late.length}>
          <Rows items={late} {...props} />
        </Section>
      )}
      {due.length > 0 && (
        <Section title="Due today" count={due.length}>
          <Rows items={due} {...props} />
        </Section>
      )}
      {reminders.length > 0 && (
        <Section title="Next reminders">
          <Rows items={reminders} {...props} />
        </Section>
      )}
      {b.today.length > 0 ? (
        <Section title="Captured today" count={b.today.length}>
          <Rows items={b.today} {...props} />
        </Section>
      ) : (
        wants + late.length + due.length === 0 && (
          <div className="empty">
            <p>A clear page.</p>
            <p className="hint">
              Hold <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Space</kbd> and talk, or press <kbd>C</kbd> and type.
            </p>
          </div>
        )
      )}
    </>
  );
}
