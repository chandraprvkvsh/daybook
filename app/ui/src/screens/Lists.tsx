import { useState } from "react";
import { type Item, KINDS, type Kind, api } from "../bridge";
import type { ListProps } from "../App";
import { useLoad } from "../hooks";
import { Icon } from "../icons";
import { Needy, Rows, Section } from "../Rows";
import { NAMES, dayOf, timeOf } from "../words";

const nowText = () => {
  const d = new Date();
  return `${dayOf(d)}T${timeOf(d)}:00`;
};

export function All({ open, openId }: ListProps) {
  const [kind, setKind] = useState<Kind | null>(null);
  const [search, setSearch] = useState("");
  const { data, fail } = useLoad(`all ${kind ?? ""} ${search}`, () => api.list(kind, search));
  return (
    <>
      <header className="page-head">
        <h1>All</h1>
      </header>
      <div className="tools">
        <label className="search">
          <Icon name="search" />
          <span className="hidden">Search</span>
          <input id="search" type="search" placeholder="Search everything you said" value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        <div className="chips" role="group" aria-label="Bucket">
          <button aria-pressed={kind === null} onClick={() => setKind(null)}>
            All
          </button>
          {KINDS.map((k) => (
            <button key={k} aria-pressed={kind === k} onClick={() => setKind(kind === k ? null : k)}>
              <Icon name={k} size={15} /> {NAMES[k]}
            </button>
          ))}
        </div>
      </div>
      {fail && <p className="error">{fail}</p>}
      {data && data.length > 0 && <Rows items={data} now={nowText()} open={open} openId={openId} />}
      {data?.length === 0 && (
        <div className="empty">
          <p>{search ? `No matches for “${search}”.` : "Nothing here yet."}</p>
          {search && <button onClick={() => setSearch("")}>Clear search</button>}
        </div>
      )}
    </>
  );
}

export function Reminders({ open, openId }: ListProps) {
  const { data } = useLoad("reminders", () => api.list("reminder", ""));
  if (!data) return null;
  const now = nowText();
  const upcoming = data.filter((i) => !i.done && i.rings && i.rings > now).sort((a, b) => (a.rings ?? "").localeCompare(b.rings ?? ""));
  const rung = data.filter((i) => !i.done && i.rings && i.rings <= now);
  const asks = data.filter((i) => i.need === "time");
  const done = data.filter((i) => i.done).slice(0, 30);
  const part = (title: string, items: Item[]) =>
    items.length > 0 && (
      <Section title={title} count={items.length}>
        <Rows items={items} now={now} open={open} openId={openId} />
      </Section>
    );
  return (
    <>
      <header className="page-head">
        <h1>Reminders</h1>
        <p className="hint">They ring while Daybook is open or in the tray. Late ones ring at the next start.</p>
      </header>
      {asks.length > 0 && (
        <Section title="Need a time" count={asks.length}>
          <ul className="cards">
            {asks.map((i) => (
              <Needy key={i.id} item={i} now={now} open={open} />
            ))}
          </ul>
        </Section>
      )}
      {part("Rang, still open", rung)}
      {part("Upcoming", upcoming)}
      {part("Done", done)}
      {data.length === 0 && (
        <div className="empty">
          <p>No reminders.</p>
          <p className="hint">Say “remind me tomorrow at nine to call the bank”.</p>
        </div>
      )}
    </>
  );
}

export function Actions({ open, openId }: ListProps) {
  const { data } = useLoad("actions", () => api.list("action", ""));
  if (!data) return null;
  const now = nowText();
  const waiting = data.filter((i) => !i.done);
  const done = data.filter((i) => i.done);
  return (
    <>
      <header className="page-head">
        <h1>Actions</h1>
        <p className="hint">Things to do outside of Daybook. It never does them itself: no sending, no opening, no commands.</p>
      </header>
      {waiting.length > 0 && (
        <Section title="Waiting for you" count={waiting.length}>
          <ul className="cards">
            {waiting.map((i) => (
              <Needy key={i.id} item={i} now={now} open={open} />
            ))}
          </ul>
        </Section>
      )}
      {done.length > 0 && (
        <Section title="Done by you" count={done.length}>
          <Rows items={done} now={now} open={open} openId={openId} />
        </Section>
      )}
      {data.length === 0 && (
        <div className="empty">
          <p>Nothing waiting.</p>
        </div>
      )}
    </>
  );
}
