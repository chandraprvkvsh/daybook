import { useState } from "react";
import { type Day, api } from "../bridge";
import type { ListProps } from "../App";
import { useDo } from "../doing";
import { useLoad } from "../hooks";
import { Icon } from "../icons";
import { Rows, Section } from "../Rows";
import { addDays, blocks, dayOf, longDay, shortDay } from "../words";

function Editable({ title, text, edited, save, children, extra }: {
  title: string;
  text: string;
  edited: boolean;
  save: (text: string) => void;
  children: React.ReactNode;
  extra?: React.ReactNode;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <section className="sheet" aria-label={title}>
      <div className="spread">
        <h2>
          {title} {edited && <span className="count">edited by you</span>}
        </h2>
        <div className="buttons">
          {extra}
          <button className="plain" onClick={() => {
              if (draft !== null) save(draft);
              setDraft(draft === null ? text : null);
            }}>
            {draft === null ? "Edit" : "Save"}
          </button>
          {draft !== null && (
            <button className="plain" onClick={() => setDraft(null)}>
              Cancel
            </button>
          )}
        </div>
      </div>
      {draft === null ? (
        children
      ) : (
        <textarea className="sheet-edit" aria-label={title} autoFocus rows={Math.max(6, draft.split("\n").length + 2)} value={draft} onChange={(e) => setDraft(e.target.value)} />
      )}
    </section>
  );
}

export function Journal({ open, openId }: ListProps) {
  const today = dayOf(new Date());
  const [day, setDay] = useState(today);
  const [busy, setBusy] = useState(false);
  const { run, copy } = useDo();
  const { data } = useLoad<Day>(`day ${day}`, () => api.day(day));
  const days = useLoad("days", api.days).data ?? [];
  const page = data?.page ?? null;
  const items = data?.items ?? [];
  const write = () => {
    setBusy(true);
    run(api.writePage(day, false), undefined, () => setBusy(false));
  };
  return (
    <>
      <header className="page-head spread">
        <div>
          <h1>{longDay(day)}</h1>
          <p className="hint">
            {page ? `Written ${page.made.slice(11, 16)}${page.plain ? ", as a plain list because the language model was away" : ""}` : "No page yet"}
            {page?.stale && " · something changed since"}
          </p>
        </div>
        <div className="buttons">
          <button className="square" aria-label="The day before" onClick={() => setDay(addDays(day, -1))}>
            <Icon name="back" />
          </button>
          <button className="square" aria-label="The day after" disabled={day >= today} onClick={() => setDay(addDays(day, 1))}>
            <Icon name="next" />
          </button>
          <button className="primary" disabled={busy || items.length === 0} onClick={write}>
            {busy ? "Writing…" : page ? "Write again" : "Write this day"}
          </button>
        </div>
      </header>
      {days.length > 1 && (
        <div className="chips" role="group" aria-label="Days">
          {days.slice(0, 7).map((d) => (
            <button key={d} aria-pressed={d === day} onClick={() => setDay(d)}>
              {shortDay(d, today)}
            </button>
          ))}
        </div>
      )}
      {page && (
        <div className="sheets">
          <Editable key={`j${day}`} title="Journal" text={page.journal} edited={page.journalEdited} save={(journal) => run(api.editPage(day, { journal }))}>
            <div className="prose">{page.journal || "Nothing personal was said on this day."}</div>
          </Editable>
          <Editable
            key={`s${day}`}
            title="Standup"
            text={page.standup}
            edited={page.standupEdited}
            save={(standup) => run(api.editPage(day, { standup }))}
            extra={
              <button className="plain" onClick={() => copy(page.standup)}>
                <Icon name="copy" size={15} /> Copy as Markdown
              </button>
            }
          >
            <div className="standup">
              {blocks(page.standup).map((b) => (
                <div key={b.title}>
                  <h3>{b.title}</h3>
                  <ul>
                    {b.lines.map((l, n) => (
                      <li key={n}>{l}</li>
                    ))}
                  </ul>
                </div>
              ))}
            </div>
          </Editable>
        </div>
      )}
      {items.length > 0 ? (
        <Section title="What it is made from" count={items.length}>
          <Rows items={items} now={`${today}T00:00:00`} open={open} openId={openId} />
        </Section>
      ) : (
        <div className="empty">
          <p>{day === today ? "No entry yet today." : "Nothing on this day."}</p>
        </div>
      )}
    </>
  );
}
