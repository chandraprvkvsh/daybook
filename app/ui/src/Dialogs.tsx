import { type ReactNode, useEffect, useRef, useState } from "react";
import { type Item, api } from "./bridge";
import { go } from "./hooks";
import { Icon, type IconName } from "./icons";

export function Dialog({ label, close, children }: { label: string; close: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    ref.current?.showModal();
    return () => {
      if (before instanceof HTMLElement) before.focus();
    };
  }, []);
  return (
    <dialog ref={ref} aria-label={label} onClose={close} onClick={(e) => e.target === ref.current && close()}>
      {children}
    </dialog>
  );
}

const KEYS: [string, string][] = [
  ["Ctrl Shift Space", "Talk: hold, or tap to start and tap to file"],
  ["Ctrl Shift L", "Start or end a conversation"],
  ["C", "Type something"],
  ["J K or arrows", "Move in a list"],
  ["Enter", "Open details"],
  ["Space", "Done, or open again"],
  ["1 to 6", "Task, note, journal, reminder, question, action"],
  ["E", "Edit the text"],
  ["S", "Set the date"],
  ["Delete", "Delete"],
  ["Ctrl Z", "Undo"],
  ["Ctrl Shift Z", "Do it again"],
  ["/", "Search"],
  ["Ctrl K", "Go to anything"],
  ["G then T A J R X", "Today, All, Journal, Reminders, Actions"],
  ["Ctrl ,", "Settings"],
  ["Esc", "Close, discard or stop"],
];

export function Shortcuts({ close }: { close: () => void }) {
  return (
    <Dialog label="Keys" close={close}>
      <h2>Keys</h2>
      <dl className="keys">
        {KEYS.map(([k, what]) => (
          <div key={k}>
            <dt>
              {k.split(" ").map((p, n) => (/^(or|to|then)$/.test(p) ? <span key={n}> {p} </span> : <kbd key={n}>{p}</kbd>))}
            </dt>
            <dd>{what}</dd>
          </div>
        ))}
      </dl>
      <button onClick={close}>Close</button>
    </Dialog>
  );
}

type Entry = { key: string; icon: IconName; name: string; then: () => void };

export function Palette({ close, open, places }: { close: () => void; open: (id: number) => void; places: [string, string, IconName][] }) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<Item[]>([]);
  const [at, setAt] = useState(0);
  useEffect(() => {
    let live = true;
    const wait = setTimeout(() => {
      const look = text.trim().length > 1 ? api.list(null, text) : Promise.resolve([]);
      look.then(
        (items) => live && setFound(items.slice(0, 8)),
        () => undefined,
      );
    }, 80);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [text]);
  const all: Entry[] = [
    ...places.filter(([, name]) => name.toLowerCase().includes(text.trim().toLowerCase())).map(([path, name, icon]) => ({ key: path, icon, name, then: () => go(path) })),
    ...found.map((i) => ({ key: String(i.id), icon: i.kind, name: i.text, then: () => open(i.id) })),
  ];
  const chosen = Math.min(at, all.length - 1);
  const take = (e: Entry | undefined) => {
    if (!e) return;
    close();
    e.then();
  };
  return (
    <Dialog label="Go to" close={close}>
      <input
        autoFocus
        className="palette-text"
        role="combobox"
        aria-expanded="true"
        aria-controls="palette-list"
        aria-activedescendant={all[chosen] ? `p-${all[chosen].key}` : undefined}
        aria-label="Go to a screen or an item"
        placeholder="Go to a screen or an item"
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setAt(0);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setAt((chosen + (e.key === "ArrowDown" ? 1 : all.length - 1)) % Math.max(1, all.length));
          } else if (e.key === "Enter") take(all[chosen]);
        }}
      />
      <ul id="palette-list" role="listbox" aria-label="Results" className="palette">
        {all.map((e, n) => (
          <li key={e.key} id={`p-${e.key}`} role="option" aria-selected={n === chosen} onClick={() => take(e)}>
            <Icon name={e.icon} /> {e.name}
          </li>
        ))}
      </ul>
      {all.length === 0 && <p className="hint">Nothing found.</p>}
    </Dialog>
  );
}
