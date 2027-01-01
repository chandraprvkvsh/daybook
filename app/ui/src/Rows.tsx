import { type ReactNode, useEffect, useRef, useState } from "react";
import { type Item, KINDS, type Kind, type Utterance, api } from "./bridge";
import { Icon } from "./icons";
import { useDo } from "./doing";
import { NAMES, due, isLate, longDay, soon } from "./words";

export function Badge({ kind }: { kind: Kind }) {
  return (
    <span className={`badge ${kind}`}>
      <Icon name={kind} size={15} />
      {NAMES[kind]}
    </span>
  );
}

export function Section({ title, count, children }: { title: string; count?: number; children: ReactNode }) {
  return (
    <section className="section" aria-label={title}>
      <h2>
        {title} {count !== undefined && <span className="count">{count}</span>}
      </h2>
      {children}
    </section>
  );
}

type RowProps = { item: Item; now: string; open: (id: number) => void; opened: boolean };

function Tick({ item }: { item: Item }) {
  const { run } = useDo();
  if (item.kind !== "task" && item.kind !== "reminder") return <span className="tick-space" />;
  return (
    <button
      className={`tick ${item.done ? "ticked" : ""}`}
      role="checkbox"
      aria-checked={item.done !== null}
      aria-label={`Done: ${item.text}`}
      onClick={() => run(api.change(item.id, { done: !item.done }), item.done ? "Opened again" : "Done")}
    >
      {item.done && <Icon name="check" size={14} />}
    </button>
  );
}

export function Row({ item, now, open, opened }: RowProps) {
  const today = now.slice(0, 10);
  const when = due(item, today);
  const late = isLate(item, now);
  return (
    <li className={`row ${item.done ? "is-done" : ""} ${opened ? "is-open" : ""}`}>
      <Tick item={item} />
      <button className="row-main" data-row={item.id} aria-expanded={opened} onClick={() => open(item.id)}>
        <Badge kind={item.kind} />
        <span className="row-text">
          <span className="row-title">{item.text}</span>
          {item.kind === "question" && item.answer && <span className="row-answer">{item.answer}</span>}
        </span>
        {item.doubt && !item.done && <span className="chip warn">Check</span>}
        {when && <span className={`chip ${late ? "late" : ""}`}>{late ? `Late · ${when}` : when}</span>}
        <span className="row-source" title={item.source === "typed" ? "Typed" : "Spoken"}>
          <Icon name={item.source === "typed" ? "keyboard" : "mic"} size={15} />
          <span className="hidden">{item.source === "typed" ? "Typed" : "Spoken"}</span>
        </span>
      </button>
    </li>
  );
}

export function Rows({ items, ...rest }: Omit<RowProps, "item" | "opened"> & { items: Item[]; openId: number | null }) {
  const { openId, ...props } = rest;
  return (
    <ul className="rows">
      {items.map((i) => (
        <Row key={i.id} item={i} opened={openId === i.id} {...props} />
      ))}
    </ul>
  );
}

/** What waits for the user: a time, a yes or no, or only a look. */
export function Needy({ item, now, open }: { item: Item; now: string; open: (id: number) => void }) {
  const { run, copy } = useDo();
  return (
    <li className="card">
      <div className="card-head">
        <Badge kind={item.kind} />
        <button className="linkish card-title" data-row={item.id} onClick={() => open(item.id)}>
          {item.text}
        </button>
      </div>
      {item.need === "time" && (
        <>
          <p className="hint">When should this ring?</p>
          <div className="buttons">
            {soon(new Date(now)).map((s) => (
              <button key={s.name} onClick={() => run(api.change(item.id, { date: s.date, time: s.time }), "Reminder set")}>
                {s.name}
              </button>
            ))}
            <button className="plain" onClick={() => open(item.id)}>
              Another time…
            </button>
          </div>
        </>
      )}
      {item.need === "confirm" && (
        <>
          {item.draft && <blockquote>{item.draft}</blockquote>}
          <p className="hint">Daybook does nothing outside of itself. This is yours to do.</p>
          <div className="buttons">
            {item.draft && (
              <button onClick={() => copy(item.draft ?? "")}>
                <Icon name="copy" size={15} /> Copy text
              </button>
            )}
            <button onClick={() => run(api.change(item.id, { kind: "task" }), "Made a task")}>Make it a task</button>
            <button onClick={() => run(api.change(item.id, { done: true }), "Done")}>I did it</button>
            <button className="plain" onClick={() => run(api.remove(item.id), "Dismissed")}>
              Dismiss
            </button>
          </div>
        </>
      )}
      {item.need === "check" && (
        <>
          <p className="hint">
            Not sure this is right. You said: <q>{item.said}</q>
          </p>
          <div className="buttons">
            <button onClick={() => run(api.change(item.id, { checked: true }), "Checked")}>It is right</button>
            <button className="plain" onClick={() => open(item.id)}>
              Change…
            </button>
          </div>
        </>
      )}
    </li>
  );
}

export function Unsorted({ u }: { u: Utterance }) {
  const { run } = useDo();
  if (u.state === "waiting") {
    return (
      <li className="card quiet">
        <p>{u.text}</p>
        <p className="hint">Kept. Waiting to be sorted.</p>
      </li>
    );
  }
  return (
    <li className="card">
      <p>{u.text}</p>
      <p className="hint">{u.note ?? "Not sorted"}. File it as:</p>
      <div className="buttons">
        {KINDS.map((k) => (
          <button key={k} onClick={() => run(api.file(u.id, k), `Filed as ${NAMES[k].toLowerCase()}`)}>
            <Icon name={k} size={15} /> {NAMES[k]}
          </button>
        ))}
        <button className="plain" onClick={() => run(api.retry(u.id))}>
          Sort again
        </button>
        <button className="plain" onClick={() => run(api.removeUtterance(u.id), "Deleted")}>
          Delete
        </button>
      </div>
    </li>
  );
}

export function Detail({ item, close, open }: { item: Item; close: () => void; open: (id: number) => void }) {
  const { run, copy } = useDo();
  const [text, setText] = useState(item.text);
  const [was, setWas] = useState(item.text);
  const box = useRef<HTMLTextAreaElement>(null);
  if (was !== item.text) {
    setWas(item.text);
    setText(item.text);
  }
  useEffect(() => {
    const el = box.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = `${el.scrollHeight}px`;
    }
  }, [text]);
  const save = () => {
    if (text.trim() && text !== item.text) run(api.change(item.id, { text }), "Edited");
  };
  const dated = item.kind === "task" || item.kind === "reminder" || item.kind === "action";
  return (
    <aside className="detail" aria-label="Details">
      <div className="spread">
        <Badge kind={item.kind} />
        <button className="square" aria-label="Close details" onClick={close}>
          <Icon name="close" />
        </button>
      </div>
      <textarea
        ref={box}
        id="detail-text"
        className="detail-text"
        aria-label="Text"
        rows={1}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            e.currentTarget.blur();
          }
        }}
      />
      {item.kind === "question" && (
        <div className="answer">
          {item.answer ?? "Not answered yet."}
          <div className="buttons">
            {item.cites.map((c) => (
              <button key={c} className="plain" onClick={() => open(c)}>
                Source {c}
              </button>
            ))}
            <button className="plain" onClick={() => run(api.askAgain(item.id))}>
              {item.answer ? "" : "Ask again"}
            </button>
          </div>
        </div>
      )}
      {item.draft && (
        <div>
          <blockquote>{item.draft}</blockquote>
          <button onClick={() => copy(item.draft ?? "")}>
            <Icon name="copy" size={15} /> Copy text
          </button>
        </div>
      )}
      <fieldset className="kinds">
        <legend>Bucket</legend>
        {KINDS.map((k, n) => (
          <button key={k} aria-pressed={item.kind === k} onClick={() => run(api.change(item.id, { kind: k }), `Moved to ${NAMES[k].toLowerCase()}`)}>
            <Icon name={k} size={15} /> {NAMES[k]} <kbd>{n + 1}</kbd>
          </button>
        ))}
      </fieldset>
      {dated && (
        <div className="fields">
          <label>
            Date
            <input type="date" id="detail-date" value={item.date ?? ""} onChange={(e) => run(api.change(item.id, { date: e.target.value }), "Changed the date")} />
          </label>
          <label>
            Time
            <input type="time" value={item.time?.slice(0, 5) ?? ""} onChange={(e) => run(api.change(item.id, { time: e.target.value }), "Changed the time")} />
          </label>
        </div>
      )}
      <dl className="facts">
        {item.said && (
          <>
            <dt>{item.source === "typed" ? "You typed" : "You said"}</dt>
            <dd>
              <q>{item.said}</q>
            </dd>
          </>
        )}
        <dt>Kept</dt>
        <dd>
          {longDay(item.created)}, {item.created.slice(11, 16)}
        </dd>
        {item.done && (
          <>
            <dt>Done</dt>
            <dd>
              {longDay(item.done)}, {item.done.slice(11, 16)}
            </dd>
          </>
        )}
      </dl>
      <div className="buttons">
        {(item.kind === "task" || item.kind === "reminder") && (
          <button onClick={() => run(api.change(item.id, { done: !item.done }), item.done ? "Opened again" : "Done")}>
            <Icon name="check" size={15} /> {item.done ? "Open again" : "Done"}
          </button>
        )}
        {item.utterance !== null && (
          <button className="plain" onClick={() => run(api.mergeBack(item.utterance ?? 0), "Filing taken back", close)}>
            Take filing back
          </button>
        )}
        <button className="plain danger" onClick={() => run(api.remove(item.id), "Deleted", close)}>
          <Icon name="trash" size={15} /> Delete
        </button>
      </div>
    </aside>
  );
}
